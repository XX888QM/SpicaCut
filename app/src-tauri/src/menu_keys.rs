
use crate::error::{CmdError, Res};
use std::collections::HashMap;
use tauri::menu::{MenuItem, MenuItemKind};
use tauri::{AppHandle, Runtime};

pub const ITEMS: [&str; 4] = ["split", "zoom_in", "zoom_out", "zoom_fit"];

const NAMED: [&str; 26] = [
    "Equal", "Minus", "Slash", "Backslash", "Semicolon", "Quote", "BracketLeft", "BracketRight", "Comma", "Period", "Backquote",
    "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown", "Delete", "Backspace", "Enter",
    "Space", "Escape", "Tab", "Insert",
];

fn valid(acc: &str) -> bool {
    let parts: Vec<&str> = acc.split('+').collect();
    let (key, mods) = parts.split_last().expect("split 至少一段");
    let key_ok = NAMED.contains(key)
        || key.strip_prefix("Key").is_some_and(|c| c.len() == 1 && c.chars().all(|c| c.is_ascii_uppercase()))
        || key.strip_prefix("Digit").is_some_and(|c| c.len() == 1 && c.chars().all(|c| c.is_ascii_digit()));
    mods.first() == Some(&"CmdOrCtrl") && mods[1..].iter().all(|m| ["Alt", "Shift", "Ctrl"].contains(m)) && key_ok
}

fn find<R: Runtime>(items: Vec<MenuItemKind<R>>, id: &str) -> Option<MenuItem<R>> {
    for it in items {
        match it {
            MenuItemKind::MenuItem(m) if m.id().0 == id => return Some(m),
            MenuItemKind::Submenu(s) => {
                if let Some(m) = s.items().ok().and_then(|x| find(x, id)) {
                    return Some(m);
                }
            }
            _ => {}
        }
    }
    None
}

pub fn set<R: Runtime>(app: &AppHandle<R>, keys: HashMap<String, Option<String>>) -> Res<HashMap<String, Option<String>>> {
    for (id, acc) in &keys {
        if !ITEMS.contains(&id.as_str()) {
            return Err(CmdError::invalid(format!("「{id}」不是能改快捷键的菜单项（能改：{}）", ITEMS.join("、"))));
        }
        if let Some(a) = acc.as_deref().filter(|a| !valid(a)) {
            return Err(CmdError::invalid(format!("快捷键写法不对：{a}（要像 CmdOrCtrl+Shift+KeyK）")));
        }
    }
    let menu = app.menu().ok_or_else(|| CmdError::not_ready("软件菜单还没好"))?;
    let items = menu.items().map_err(|e| CmdError::new("io", format!("读菜单出错：{e}")))?;
    for (id, acc) in &keys {
        let item = find(items.clone(), id).ok_or_else(|| CmdError::not_ready(format!("菜单里找不到「{id}」")))?;
        item.set_accelerator(acc.as_deref()).map_err(|e| CmdError::new("io", format!("菜单快捷键没改成：{e}")))?;
    }
    LAST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).extend(keys.clone());
    Ok(keys)
}

static LAST: std::sync::Mutex<Option<HashMap<String, Option<String>>>> = std::sync::Mutex::new(None);

pub fn reapply<R: Runtime>(app: &AppHandle<R>) {
    let keys = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    if !keys.is_empty() {
        let _ = set(app, keys);
    }
}

#[cfg(test)]
mod tests {
    use super::valid;

    #[test]
    fn accelerator_text() {
        for ok in ["CmdOrCtrl+KeyB", "CmdOrCtrl+KeyK", "CmdOrCtrl+Equal", "CmdOrCtrl+Minus", "CmdOrCtrl+Digit0", "CmdOrCtrl+Alt+Shift+KeyM", "CmdOrCtrl+Backslash"] {
            assert!(valid(ok), "{ok}");
        }
        for bad in ["KeyB", "CmdOrCtrl+", "CmdOrCtrl+Kb", "CmdOrCtrl+Super+KeyB", "Shift+CmdOrCtrl+KeyB", "CmdOrCtrl+Keyk", "CmdOrCtrl+F13"] {
            assert!(!valid(bad), "{bad}");
        }
    }
}
