
use serde::ser::SerializeStruct;
use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdError {
    pub code: String,
    pub message: String,
}

pub type Res<T> = Result<T, CmdError>;

impl CmdError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        CmdError {
            code: code.into(),
            message: message.into(),
        }
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not_found", message)
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid", message)
    }
    pub fn not_ready(message: impl Into<String>) -> Self {
        Self::new("not_ready", message)
    }
    pub fn busy(message: impl Into<String>) -> Self {
        Self::new("busy", message)
    }
}

impl Serialize for CmdError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::diag::line("出错", &format!("{}：{}", self.code, self.message));
        let mut st = s.serialize_struct("CmdError", 2)?;
        st.serialize_field("code", &self.code)?;
        st.serialize_field("message", &self.message)?;
        st.end()
    }
}

impl fmt::Display for CmdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CmdError {}

impl From<std::io::Error> for CmdError {
    fn from(e: std::io::Error) -> Self {
        Self::new("io", format!("读写文件出错：{e}"))
    }
}

impl From<serde_json::Error> for CmdError {
    fn from(e: serde_json::Error) -> Self {
        Self::new("parse", format!("文件内容看不懂：{e}"))
    }
}

impl From<yunxin_models::Error> for CmdError {
    fn from(e: yunxin_models::Error) -> Self {
        let code = match e {
            yunxin_models::Error::UnknownPack(_) | yunxin_models::Error::NotInstalled(_) => {
                "not_found"
            }
            yunxin_models::Error::Cancelled => "cancelled",
            _ => "io",
        };
        Self::new(code, e.to_string())
    }
}

impl From<yunxin_media::MediaError> for CmdError {
    fn from(e: yunxin_media::MediaError) -> Self {
        let code = match e {
            yunxin_media::MediaError::NotFound(_) => "not_found",
            yunxin_media::MediaError::Cancelled => "cancelled",
            _ => "io",
        };
        Self::new(code, e.to_string())
    }
}

impl From<yunxin_core::Error> for CmdError {
    fn from(e: yunxin_core::Error) -> Self {
        let code = serde_json::to_value(e.code)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "invalid".into());
        CmdError {
            code,
            message: e.message,
        }
    }
}
