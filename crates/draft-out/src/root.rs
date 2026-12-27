
use std::path::{Path, PathBuf};

pub fn drafts_root(home: &Path) -> Option<PathBuf> {
    let base = if cfg!(target_os = "macos") {
        home.join("Movies")
    } else if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
    } else {
        return None;
    };
    drafts_root_in(&base.join("JianyingPro").join("User Data"))
}

pub fn drafts_root_in(user: &Path) -> Option<PathBuf> {
    let chosen = std::fs::read(user.join("Config").join("globalSetting"))
        .ok()
        .and_then(|b| custom_draft_path(&String::from_utf8_lossy(&b)));
    chosen.map(PathBuf::from).into_iter().chain([user.join("Projects").join("com.lveditor.draft")]).find(|d| d.is_dir())
}

pub fn custom_draft_path(settings: &str) -> Option<String> {
    let mut section = "General";
    for row in settings.trim_start_matches('\u{feff}').lines() {
        let line = row.trim();
        if let Some(h) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = h;
            continue;
        }
        if section != "General" {
            continue;
        }
        let Some(rest) = line.strip_prefix("currentCustomDraftPath") else { continue };
        let Some(value) = rest.trim_start().strip_prefix('=') else { continue };
        let value = value.trim_start();
        let value = if value.starts_with('"') && value.ends_with('"') { value.get(1..value.len().saturating_sub(1)).unwrap_or("") } else { value };
        let path = unescape(value);
        return (!path.is_empty()).then_some(path);
    }
    None
}

fn unescape(s: &str) -> String {
    let mut units: Vec<u16> = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut b = [0u16; 2];
            units.extend_from_slice(c.encode_utf16(&mut b));
            continue;
        }
        let Some(e) = chars.next() else { break };
        if e == 'x' && chars.peek().is_some_and(|h| h.is_ascii_hexdigit()) {
            let mut hex = String::new();
            while hex.len() < 4 && chars.peek().is_some_and(|h| h.is_ascii_hexdigit()) {
                hex.push(chars.next().unwrap_or('0'));
            }
            units.push(u16::from_str_radix(&hex, 16).unwrap_or(0));
            continue;
        }
        let ch = match e {
            '0' => '\0',
            'a' => '\x07',
            'b' => '\x08',
            'f' => '\x0c',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'v' => '\x0b',
            other => other,
        };
        let mut b = [0u16; 2];
        units.extend_from_slice(ch.encode_utf16(&mut b));
    }
    String::from_utf16_lossy(&units)
}
