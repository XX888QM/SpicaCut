
use crate::error::{CmdError, Res};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, Runtime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Zh,
    En,
}

static EN: AtomicBool = AtomicBool::new(false);

pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

pub fn tr<'a>(zh: &'a str, en_text: &'a str) -> &'a str {
    if en() { en_text } else { zh }
}

pub fn product_name() -> &'static str {
    tr(crate::PRODUCT_NAME, "SpicaCut")
}

pub fn set<R: Runtime>(app: &AppHandle<R>, lang: Lang) -> Res<()> {
    EN.store(lang == Lang::En, Ordering::Relaxed);
    let menu = crate::menu::build(app).map_err(|e| CmdError::new("io", format!("菜单没造成：{e}")))?;
    app.set_menu(menu).map_err(|e| CmdError::new("io", format!("菜单没换上：{e}")))?;
    crate::menu_keys::reapply(app);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(product_name());
    }
    Ok(())
}

pub fn from_settings<R: Runtime>(app: &AppHandle<R>, ui: &serde_json::Map<String, serde_json::Value>) {
    if ui.get("lang").and_then(|v| v.as_str()) == Some("en") {
        let _ = set(app, Lang::En);
    }
}
