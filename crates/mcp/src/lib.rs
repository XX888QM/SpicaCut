
#[cfg(feature = "agent")]
pub mod agent;
pub mod bridge;
pub mod clients;
pub mod editor;
pub mod server;
pub mod tools;

pub use editor::{Action, Editor, ExportSpec, Note, Project, Reply, Say};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edition {
    pub customer: bool,
}

impl Edition {
    pub fn from_env() -> Self {
        Edition { customer: std::env::var("YUNXIN_EDITION").is_ok_and(|v| v == "customer") }
    }
    pub fn app_name(self) -> &'static str {
        "帧穗 SpicaCut"
    }
    pub fn server_name(self) -> &'static str {
        if self.customer { "yunxin-jianji-pro" } else { "yunxin-jianji" }
    }
    pub fn app_id(self) -> &'static str {
        if self.customer { "com.yunxinzc.jianji.pro" } else { "com.yunxinzc.jianji" }
    }
}
