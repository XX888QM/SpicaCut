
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
    #[cfg(test)]
    if let Some(on) = FORCE.with(|f| f.get()) {
        return on;
    }
    EN.load(Ordering::Relaxed)
}

#[cfg(test)]
thread_local! {
    static FORCE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn force(en: bool) -> impl Drop {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FORCE.with(|f| f.set(None));
        }
    }
    FORCE.with(|f| f.set(Some(en)));
    Reset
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

#[cfg(debug_assertions)]
pub fn menu_text<R: Runtime>(app: &AppHandle<R>) -> serde_json::Value {
    use tauri::menu::MenuItemKind;
    let mut lines = Vec::new();
    for top in app.menu().and_then(|m| m.items().ok()).unwrap_or_default() {
        if let MenuItemKind::Submenu(s) = top {
            let head = s.text().unwrap_or_default();
            for it in s.items().unwrap_or_default() {
                match it {
                    MenuItemKind::MenuItem(m) => lines.push(format!("{head} > {}|{}", m.text().unwrap_or_default(), m.id().0)),
                    MenuItemKind::Predefined(m) => lines.push(format!("{head} > {}", m.text().unwrap_or_default())),
                    _ => {}
                }
            }
        }
    }
    let title = app.get_webview_window("main").and_then(|w| w.title().ok()).unwrap_or_default();
    serde_json::json!({ "lines": lines, "title": title, "en": en() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_by_language_and_keeps_the_brand() {
        assert_eq!(tr("设置…", "Settings…"), "设置…");
        assert_eq!(product_name(), crate::PRODUCT_NAME);
        let _english = force(true);
        assert_eq!(tr("设置…", "Settings…"), "Settings…");
        assert_eq!(product_name(), "SpicaCut");
        let l: Lang = serde_json::from_str("\"en\"").unwrap();
        assert_eq!(l, Lang::En);
        assert!(serde_json::from_str::<Lang>("\"english\"").is_err());
    }
}
