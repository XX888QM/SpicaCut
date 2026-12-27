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
