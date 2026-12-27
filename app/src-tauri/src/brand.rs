use crate::settings::SettingsStore;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Debug, Default, PartialEq)]
pub struct Brand {
    pub company: String,
    pub intro: String,
    pub outro: String,
    pub selling_points: String,
    pub scripts: String,
}

pub(crate) static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)-----BEGIN [\w ]*PRIVATE KEY-----|(?:AKIA|ASIA)[A-Z0-9]{16}|(?-u:\b)(?:sk|ghp|xox[baprs])[-_][\w-]{10,}|(?-u:\b)bearer\s+\S+",
        r"|(?:^|[^a-z0-9])(?:(?:(?:api|access|refresh|session|auth|id|app|client|service|private|secret)[\s_.-]*)?(?:token|secret)|(?:api|access|app|client|private|secret)[\s_.-]*key|password|passwd|passphrase|pwd)[\x22']?(?:\s*[:=]\s*|\s+)\S",
        r"|(?:密码|口令|私钥|密钥|秘钥|令牌|银行卡号|身份证号|验证码)[\x22']?(?:(?:\s*[:=是为]\s*|\s+)\S|[A-Za-z0-9]{4,})",
    ))
    .unwrap()
});

fn clean(v: &Value, key: &str, max: usize) -> String {
    let s = v[key].as_str().unwrap_or_default().trim();
    if s.chars().count() > max || SECRET.is_match(s) {
        return String::new();
    }
    s.to_owned()
}

pub fn active(settings: &SettingsStore) -> Option<Brand> {
    let ui = settings.load().ui;
    let lib: Value = serde_json::from_str(ui.get("brandLibrary")?.as_str()?).ok()?;
    let id = lib["active"].as_str().filter(|s| !s.is_empty())?;
    let p = lib["profiles"].as_array()?.iter().find(|p| p["id"].as_str() == Some(id))?;
    let brand = Brand {
        company: clean(p, "company", 64),
        intro: clean(p, "intro", 80),
        outro: clean(p, "outro", 80),
        selling_points: clean(p, "sellingPoints", 2000),
        scripts: clean(p, "scripts", 4000),
    };
    (!brand.company.is_empty()).then_some(brand)
}

pub fn lines(settings: &SettingsStore) -> Vec<String> {
    let brand = active(settings);
    let shop = settings.load().shop.name.unwrap_or_default().trim().to_owned();
    let name = brand.as_ref().map_or(shop, |b| b.company.clone());
    if name.is_empty() {
        return vec![];
    }
    let mut out = vec![format!("店名/品牌：{name}")];
    if let Some(b) = brand {
        for (label, text) in [("片头口号", &b.intro), ("片尾口号", &b.outro), ("卖点", &b.selling_points), ("常用话术", &b.scripts)] {
            if !text.is_empty() {
                out.push(format!("{label}：{text}"));
            }
        }
    }
    out
}

pub fn prompt(settings: &SettingsStore) -> String {
    let lines = lines(settings);
    if lines.is_empty() {
        return String::new();
    }
    format!("\n\n【用户的品牌资料】写文案、标题、片头片尾时优先用这里的店名和说法，没写的不要编造：\n{}", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store(ui: Value, shop: Option<&str>) -> (tempfile::TempDir, SettingsStore) {
        let d = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(d.path());
        let mut patch = json!({ "ui": ui });
        if let Some(n) = shop {
            patch["shop"] = json!({ "name": n });
        }
        s.set(&patch).unwrap();
        (d, s)
    }

    fn library(profiles: Value, active: &str) -> Value {
        json!({ "brandLibrary": json!({ "profiles": profiles, "active": active }).to_string() })
    }

    #[test]
    fn brand_wins_over_shop_name_and_contact_and_secrets_stay_out() {
        let p = json!([{ "id": "a", "company": "星河租车", "contact": "13800138000", "intro": "出门好租车", "outro": "", "sellingPoints": "每天 99 元\n免押金", "scripts": "password=abc123", "logo": "/x/logo.png" }]);
        let (_d, s) = store(library(p, "a"), Some("别的店"));
        let text = lines(&s).join("\n");
        assert!(text.contains("店名/品牌：星河租车") && text.contains("出门好租车") && text.contains("免押金"));
        assert!(!text.contains("别的店") && !text.contains("13800138000") && !text.contains("abc123") && !text.contains("logo"));
        assert!(prompt(&s).contains("星河租车"));
    }

    #[test]
    fn nothing_is_added_when_there_is_no_brand_and_shop_name_is_the_fallback() {
        let (_d, empty) = store(json!({}), None);
        assert!(lines(&empty).is_empty() && prompt(&empty).is_empty());
        let (_d, unselected) = store(library(json!([{ "id": "a", "company": "甲" }]), ""), None);
        assert!(lines(&unselected).is_empty());
        let (_d, shop) = store(library(json!([]), ""), Some("设置里的店"));
        assert_eq!(lines(&shop), vec!["店名/品牌：设置里的店".to_string()]);
    }

    #[test]
    fn mcp_brief_shows_the_brand_read_only_and_adds_nothing_when_empty() {
        use yunxin_mcp::Editor;
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let app = std::sync::Arc::new(crate::App::new(dirs, d.join("exe"), false, None, std::sync::Arc::new(|_, _| {})).unwrap());
        let id = app.store.create(Some("品牌"), |_| json!(yunxin_core::Project::default())).unwrap().id;
        let host = crate::bridge::Host(app.clone());
        let before = host.brief(&id).unwrap().lines;
        assert!(!before.join("\n").contains("品牌库"));
        let p = json!([{ "id": "a", "company": "星河租车", "intro": "出门好租车", "contact": "13800138000" }]);
        app.settings.set(&json!({ "ui": library(p, "a") })).unwrap();
        let after = host.brief(&id).unwrap().lines.join("\n");
        assert!(after.contains("品牌库") && after.contains("星河租车") && after.contains("出门好租车") && !after.contains("13800138000"));
        let raw = app.settings.load().ui["brandLibrary"].clone();
        let _ = host.apply(&id, &[], &[]);
        assert_eq!(app.settings.load().ui["brandLibrary"], raw);
    }
}

#[cfg(test)]
mod props_shell_data {
    use super::*;
    use serde_json::json;

    #[test]
    fn brand_lines_never_carry_secret_looking_or_oversized_fields() {
        let vocab: Vec<String> = vec![
            "星河租车".into(), "  门店 ".into(), String::new(), "sk-abcdefghijklmnop".into(), "password: hunter2".into(), "密码：123456".into(),
            "Bearer abc.def".into(), "api_key=xyz".into(), "令牌是abc".into(), "欢迎光临\n到店有礼".into(), "好".repeat(70), "卖".repeat(2001),
            "-----BEGIN RSA PRIVATE KEY-----".into(), "我们的口号：安心出行".into(),
        ];
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        let limits = [("片头口号", 80), ("片尾口号", 80), ("卖点", 2000), ("常用话术", 4000)];
        for case in 0..300 {
            let d = tempfile::tempdir().unwrap();
            let s = SettingsStore::new(d.path());
            let fields = ["company", "intro", "outro", "sellingPoints", "scripts"];
            let mut profile = json!({ "id": "b1" });
            for f in fields {
                profile[f] = json!(vocab[next(vocab.len())]);
            }
            let active = if next(4) == 0 { "别的" } else { "b1" };
            let shop = (next(2) == 0).then(|| vocab[next(vocab.len())].clone());
            let mut patch = json!({ "ui": { "brandLibrary": json!({ "profiles": [profile.clone()], "active": active }).to_string() } });
            if let Some(n) = &shop {
                patch["shop"] = json!({ "name": n });
            }
            s.set(&patch).unwrap();
            let lines = lines(&s);
            let input = format!("第 {case} 组：品牌 {profile}、选的 {active}、店名 {shop:?} → {lines:?}");
            let company = profile["company"].as_str().unwrap().trim().to_string();
            let brand_ok = active == "b1" && !company.is_empty() && company.chars().count() <= 64 && !SECRET.is_match(&company);
            let shop_name = shop.as_deref().unwrap_or_default().trim().to_string();
            let name = if brand_ok { company.clone() } else { shop_name.clone() };
            if name.is_empty() {
                assert!(lines.is_empty(), "{input}");
                continue;
            }
            assert_eq!(lines[0], format!("店名/品牌：{name}"), "{input}");
            for line in &lines[1..] {
                assert!(brand_ok, "{input}：没用品牌库却多了品牌的行");
                let (label, text) = line.split_once('：').unwrap();
                let max = limits.iter().find(|(l, _)| *l == label).unwrap_or_else(|| panic!("{input}：不认识的行 {line}")).1;
                assert!(!text.is_empty() && text.chars().count() <= max && text.trim() == text, "{input}：{line}");
                assert!(!SECRET.is_match(text), "{input}：像密钥密码的进了给 AI 的话：{line}");
            }
        }
    }
}
