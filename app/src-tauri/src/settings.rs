
use crate::dirs::write_atomic;
use crate::error::{CmdError, Res};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use yunxin_ai::Provider;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettings {
    #[serde(default)]
    pub provider: AiProvider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default)]
    pub thinking: bool,
    #[serde(default)]
    pub vision: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProvider {
    #[default]
    Custom,
}

impl AiProvider {
    pub fn key_name(self) -> &'static str {
        "custom"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default)]
    pub codec: crate::export::VideoCodec,
    #[serde(default)]
    pub quality: crate::export::Quality,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSettings {
    #[serde(default = "yes")]
    pub keep_pitch: bool,
    #[serde(default = "yes")]
    pub scrub_audio: bool,
    #[serde(default = "yes")]
    pub proxy_on: bool,
    #[serde(default = "default_proxy_size")]
    pub proxy_size: u32,
    #[serde(default = "yes")]
    pub fine_preview: bool,
}

fn default_proxy_size() -> u32 { 540 }

impl Default for PreviewSettings {
    fn default() -> Self {
        PreviewSettings {
            keep_pitch: true,
            scrub_audio: true,
            proxy_on: true,
            proxy_size: default_proxy_size(),
            fine_preview: true,
        }
    }
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSettings {
    #[serde(default)]
    pub auto_empty_bin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
}

impl Default for StorageSettings {
    fn default() -> Self {
        StorageSettings { auto_empty_bin: false, home: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSettings {
    #[serde(default)]
    pub copy_on_import: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ShopSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CloneVoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voices: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalVoice {
    #[serde(flatten)]
    pub paths: CloneVoice,
    #[serde(default)]
    pub enabled: bool,
}

impl LocalVoice {
    pub fn program(&self) -> Option<yunxin_ai::tts::LocalTts> {
        let (home, voices) = (self.paths.home.as_deref()?, self.paths.voices.as_deref()?);
        (self.enabled && !home.trim().is_empty() && !voices.trim().is_empty()).then(|| yunxin_ai::tts::LocalTts::new(home, voices))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub ai: AiSettings,
    pub export: ExportSettings,
    #[serde(default)]
    pub preview: PreviewSettings,
    #[serde(default)]
    pub shop: ShopSettings,
    #[serde(default)]
    pub storage: StorageSettings,
    #[serde(default)]
    pub media: MediaSettings,
    #[serde(default)]
    pub ui: Map<String, Value>,
    #[serde(default, rename = "cloneVoice", skip_serializing_if = "Option::is_none")]
    pub clone_voice: Option<CloneVoice>,
    #[serde(default, rename = "localVoice", skip_serializing_if = "Option::is_none")]
    pub local_voice: Option<LocalVoice>,
}

impl Default for Settings {
    fn default() -> Self {
        serde_json::from_value(json!({ "ai": {}, "export": {} })).expect("默认设置")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Secrets {
    #[serde(default)]
    pub keys: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "activation")]
    pub legacy_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_base_url: Option<String>,
}

impl Secrets {
    fn key_for(&self, ai: &AiSettings) -> Option<&str> {
        let base = ai.base_url.as_deref()?;
        if !Provider::valid_base_url(base) || self.custom_base_url.as_deref().is_some_and(|url| url != base) {
            return None;
        }
        self.keys.get(ai.provider.key_name())?.as_str().filter(|k| !k.trim().is_empty())
    }
}

pub fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "…".into();
    }
    let head: String = chars[..3].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

pub fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let t = target.as_object_mut().expect("刚设成对象");
    for (k, v) in p {
        if v.is_null() {
            t.remove(k);
        } else {
            merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
        }
    }
}

fn dropped(patch: &Value, kept: &Value, at: &str) -> Vec<String> {
    let Value::Object(p) = patch else { return vec![] };
    let mut out = Vec::new();
    for (k, v) in p {
        let here = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
        if v.is_null() || here == "ui" {
            continue;
        }
        match kept.get(k) {
            None => out.push(here),
            Some(x) => out.extend(dropped(v, x, &here)),
        }
    }
    out
}

pub struct SettingsStore {
    file: PathBuf,
    secrets_file: PathBuf,
    lock: Mutex<()>,
}

impl SettingsStore {
    pub fn new(data: &std::path::Path) -> SettingsStore {
        SettingsStore {
            file: data.join("settings.json"),
            secrets_file: data.join("secrets.json"),
            lock: Mutex::new(()),
        }
    }

    pub fn load(&self) -> Settings {
        let mut settings: Settings = std::fs::read(&self.file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|mut v| {
                if let Some(ai) = v.get_mut("ai") {
                    if ai["provider"] != "custom" {
                        *ai = json!({});
                    }
                }
                serde_json::from_value(v).ok()
            })
            .unwrap_or_default();
        if settings.ai.base_url.as_deref().is_some_and(|url| !Provider::valid_base_url(url)) {
            settings.ai.base_url = None;
            settings.ai.vision = false;
        }
        if !matches!(settings.preview.proxy_size, 540 | 720 | 1080) {
            settings.preview.proxy_size = default_proxy_size();
        }
        settings
    }

    pub fn secrets(&self) -> Secrets {
        self.read_secrets().unwrap_or_default()
    }

    fn read_secrets(&self) -> Res<Secrets> {
        match std::fs::read(&self.secrets_file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| CmdError::invalid("密钥文件损坏，无法更新")),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Secrets::default()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn ai_config(&self) -> (AiSettings, Option<String>) {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let ai = self.load().ai;
        let key = self.secrets().key_for(&ai).map(str::to_owned);
        (ai, key)
    }

    pub fn secrets_file(&self) -> &std::path::Path {
        &self.secrets_file
    }

    pub fn save_secrets(&self, s: &Secrets) -> Res<()> {
        use std::io::Write;
        let dir = self.secrets_file.parent().ok_or_else(|| CmdError::invalid("设置目录不可用"))?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec_pretty(s)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.secrets_file).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn view(&self) -> Value {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.view_unlocked()
    }

    fn view_unlocked(&self) -> Value {
        let settings = self.load();
        let mut v = serde_json::to_value(&settings).unwrap_or(Value::Null);
        v["ai"]["keys"] = json!({});
        if let Some(key) = self.secrets().key_for(&settings.ai) {
            v["ai"]["keys"]["custom"] = Value::String(mask(key));
        }
        v
    }

    pub fn set(&self, patch: &Value) -> Res<Value> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if !patch.is_object() {
            return Err(CmdError::invalid("设置的改动要是一个对象"));
        }
        let current = self.load();
        let mut patch = patch.clone();
        let keys = patch
            .get_mut("ai")
            .and_then(Value::as_object_mut)
            .and_then(|a| a.remove("keys"));
        let mut cur = serde_json::to_value(&current)?;
        merge_patch(&mut cur, &patch);
        let mut next: Settings =
            serde_json::from_value(cur).map_err(|e| CmdError::invalid(format!("设置不对：{e}")))?;
        if let Some(local) = &mut next.local_voice {
            let changed = current.local_voice.as_ref().map(|old| &old.paths) != Some(&local.paths);
            if patch["localVoice"]["enabled"] == true {
                if changed || patch["localVoice"]["home"].as_str().is_none() || patch["localVoice"]["voices"].as_str().is_none() {
                    return Err(CmdError::invalid("请先保存两个目录，再确认允许运行本地配音程序"));
                }
                let program = local.program().ok_or_else(|| CmdError::invalid("请先选择配音程序和声音库目录"))?;
                program.validate().map_err(|e| CmdError::invalid(e.message))?;
            } else if changed {
                local.enabled = false;
            }
        }
        if !matches!(next.preview.proxy_size, 540 | 720 | 1080) {
            return Err(CmdError::invalid("代理清晰度只能选 540、720 或 1080"));
        }
        let lost = dropped(&patch, &serde_json::to_value(&next)?, "");
        if !lost.is_empty() {
            return Err(CmdError::invalid(format!("设置里没有这几项：{}", lost.join("、"))));
        }
        let url_changed = next.ai.base_url != current.ai.base_url;
        let changed = url_changed || next.ai.model != current.ai.model;
        let invalid_url = || CmdError::invalid(crate::lang::tr(Provider::INVALID_URL_ZH, Provider::INVALID_URL_EN));
        if url_changed && next.ai.base_url.as_deref().is_some_and(|url| !Provider::valid_base_url(url)) {
            return Err(invalid_url());
        }
        if next.ai.model != current.ai.model && next.ai.model.as_deref().is_some_and(|name| name.trim().is_empty()) {
            return Err(CmdError::invalid("模型名称不能为空"));
        }
        let enable = patch["ai"]["vision"] == true;
        if enable && (changed || patch["ai"]["baseUrl"].as_str().is_none() || patch["ai"]["model"].as_str().is_none()) {
            return Err(CmdError::invalid("请先保存接口地址和模型，再确认允许发送画面"));
        }
        if changed {
            next.ai.vision = false;
        }
        let mut rollback = None;
        if url_changed || keys.is_some() || enable {
            let previous = self.read_secrets()?;
            let mut secrets = previous.clone();
            if url_changed && secrets.custom_base_url.is_none() && secrets.keys.contains_key("custom") {
                secrets.custom_base_url = Some(current.ai.base_url.unwrap_or_default());
            }
            if let Some(keys) = keys {
                let Value::Object(keys) = keys else {
                    return Err(CmdError::invalid("ai.keys 要是一个对象"));
                };
                for (k, v) in keys {
                    if k != next.ai.provider.key_name() {
                        return Err(CmdError::invalid("不支持这个密钥名称"));
                    }
                    match v {
                        Value::Null => {
                            secrets.keys.remove(&k);
                            secrets.custom_base_url = None;
                            next.ai.vision = false;
                        }
                        Value::String(t) if !t.trim().is_empty() && t.len() <= 500 => {
                            let url = next.ai.base_url.as_deref().ok_or_else(invalid_url)?;
                            secrets.keys.insert(k, Value::String(t.trim().into()));
                            secrets.custom_base_url = Some(url.to_owned());
                        }
                        _ => return Err(CmdError::invalid("钥匙要是一段字")),
                    }
                }
            }
            if enable && (secrets.key_for(&next.ai).is_none() || next.ai.model.as_deref().is_none_or(|name| name.trim().is_empty())) {
                return Err(CmdError::invalid("请先填写接口地址、模型和密钥"));
            }
            if previous != secrets {
                self.save_secrets(&secrets)?;
                rollback = Some(previous);
            }
        }
        if let Err(err) = write_atomic(&self.file, &serde_json::to_vec_pretty(&next)?) {
            if let Some(previous) = rollback {
                self.save_secrets(&previous)?;
            }
            return Err(err.into());
        }
        Ok(self.view_unlocked())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn local_voice_requires_separate_consent_for_saved_paths() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        let home = t.path().join("program");
        let voices = t.path().join("voices");
        let legacy = json!({"home": home, "voices": voices});
        s.set(&json!({"cloneVoice": legacy})).unwrap();
        assert!(s.load().local_voice.is_none());
        let allow = json!({"localVoice": {"home": home, "voices": voices, "enabled": true}});
        assert!(s.set(&allow).is_err());
        s.set(&json!({"localVoice": legacy})).unwrap();
        assert!(s.set(&json!({"localVoice":{"enabled":true}})).is_err());
        assert!(s.set(&allow).is_err());
        std::fs::create_dir_all(home.join(".venv/bin")).unwrap();
        std::fs::create_dir_all(&voices).unwrap();
        let py = home.join(".venv/bin/python");
        std::fs::write(&py, b"").unwrap();
        std::fs::set_permissions(&py, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(s.set(&allow).unwrap_err().message.contains("voice.py"));
        std::fs::write(home.join("voice.py"), b"").unwrap();
        s.set(&allow).unwrap();
        assert!(SettingsStore::new(t.path()).load().local_voice.unwrap().program().is_some());
        for field in ["home", "voices"] {
            s.set(&json!({"localVoice": {(field): "/changed"}})).unwrap();
            assert!(s.load().local_voice.unwrap().program().is_none());
            assert!(s.set(&allow).is_err());
            s.set(&json!({"localVoice": legacy})).unwrap();
            assert!(s.load().local_voice.unwrap().program().is_none());
            s.set(&allow).unwrap();
        }
        s.set(&json!({"localVoice":{"enabled":false}})).unwrap();
        assert!(s.load().local_voice.unwrap().program().is_none());
        s.set(&json!({"localVoice":null})).unwrap();
        assert_eq!(s.view()["cloneVoice"], legacy);
    }

    #[test]
    fn preview_preferences_are_validated_and_persisted() {
        let t = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(t.path());
        assert_eq!(store.load().preview, PreviewSettings::default());
        std::fs::write(&store.file, r#"{"ai":{},"export":{},"preview":{"proxySize":7,"keepPitch":false}}"#).unwrap();
        assert_eq!(store.load().preview.proxy_size, 540);
        assert!(!store.load().preview.keep_pitch);
        store.set(&json!({"preview":{"proxySize":720,"finePreview":false}})).unwrap();
        store.set(&json!({"preview":{"proxyOn":false}})).unwrap();
        for n in [0, 539, 1440] {
            assert!(store.set(&json!({"preview":{"proxySize":n,"proxyOn":true}})).is_err());
        }
        let p = SettingsStore::new(t.path()).load().preview;
        assert_eq!((p.proxy_on, p.proxy_size, p.fine_preview), (false, 720, false));
        store.set(&json!({"preview":{"proxySize":1080,"proxyOn":true}})).unwrap();
        assert_eq!(store.load().preview.proxy_size, 1080);
    }

    #[test]
    fn old_provider_is_never_reused_or_disclosed() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        std::fs::write(&s.file, r#"{"ai":{"provider":"legacy","model":"old","baseUrl":"https://example.org","vision":true},"export":{},"ui":{"theme":"dark"},"cloneVoice":{"home":"/a"}}"#).unwrap();
        std::fs::write(&s.secrets_file, r#"{"keys":{"legacy":"unused","custom":"unbound"},"activation":"unused-code"}"#).unwrap();
        let view = s.view();
        assert_eq!(view["ai"], json!({"provider":"custom","vision":false,"thinking":false,"keys":{}}));
        assert_eq!(view["ui"]["theme"], "dark");
        assert_eq!(view["cloneVoice"]["home"], "/a");
        assert_eq!(s.secrets_file(), t.path().join("secrets.json"));
        assert!(s.set(&json!({"ai":{"keys":{"legacy":"replacement"}}})).is_err());
        s.set(&json!({"ai":{"baseUrl":"https://example.org","model":"mock-1"}})).unwrap();
        assert!(s.ai_config().1.is_none());
        assert_eq!(s.secrets().keys["legacy"], "unused");
        assert_eq!(s.secrets().legacy_secret.as_deref(), Some("unused-code"));
        assert_eq!(s.secrets().keys["custom"], "unbound");
    }

    #[test]
    fn old_insecure_urls_cannot_reuse_credentials_or_visual_consent() {
        for old in ["http://example.org/v1", "http://192.168.1.20/v1", "https://test-credential@example.org", "https://example.org/?key=test-credential"] {
            let t = tempfile::tempdir().unwrap();
            let s = SettingsStore::new(t.path());
            let config = json!({"ai":{"provider":"custom","model":"m1","baseUrl":old,"vision":true},"export":{},"ui":{"theme":"dark"}});
            std::fs::write(&s.file, serde_json::to_vec(&config).unwrap()).unwrap();
            std::fs::write(&s.secrets_file, r#"{"keys":{"custom":"original"}}"#).unwrap();
            let (ai, key) = s.ai_config();
            assert!(ai.base_url.is_none() && !ai.vision && key.is_none());
            assert_eq!(s.view()["ai"]["keys"], json!({}));
            assert_eq!(s.view()["ui"]["theme"], "dark");
            assert_eq!(s.view()["ai"]["model"], "m1");
            assert!(s.view()["ai"].get("baseUrl").is_none());
            for en in [true, false] {
                let _lang = crate::lang::force(en);
                let error = s.set(&json!({"ai":{"baseUrl":old}})).unwrap_err();
                assert_eq!(error.message, if en { Provider::INVALID_URL_EN } else { Provider::INVALID_URL_ZH });
            }
            assert_eq!(std::fs::read(&s.file).unwrap(), serde_json::to_vec(&config).unwrap());
            s.set(&json!({"ai":{"baseUrl":"https://example.org/v1"}})).unwrap();
            assert!(s.ai_config().1.is_none());
            assert_eq!(s.secrets().keys["custom"], "original");
        }
    }

    #[test]
    fn key_and_visual_consent_stay_with_their_target() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        let first = "https://example.org/v1";
        let second = "https://example.org/v2";
        std::fs::write(&s.file, serde_json::to_vec(&json!({"ai":{"provider":"custom","model":"m1","baseUrl":first},"export":{}})).unwrap()).unwrap();
        std::fs::write(&s.secrets_file, r#"{"keys":{"custom":"original"}}"#).unwrap();
        let consent = json!({"ai":{"baseUrl":first,"model":"m1","vision":true}});
        assert!(!s.ai_config().0.vision);
        assert!(s.set(&json!({"ai":{"vision":true}})).is_err());
        s.set(&consent).unwrap();
        assert!(SettingsStore::new(t.path()).ai_config().0.vision);
        s.set(&json!({"ai":{"model":"m2"}})).unwrap();
        assert!(!s.ai_config().0.vision);
        assert_eq!(s.ai_config().1.as_deref(), Some("original"));
        assert!(s.set(&consent).is_err());
        assert_eq!(s.load().ai.model.as_deref(), Some("m2"));
        s.set(&json!({"ai":{"model":"m2","baseUrl":first,"vision":true}})).unwrap();
        s.set(&json!({"ai":{"baseUrl":second}})).unwrap();
        assert!(!s.ai_config().0.vision);
        assert!(s.ai_config().1.is_none());
        assert_eq!(s.view()["ai"]["keys"], json!({}));
        assert!(s.set(&json!({"ai":{"baseUrl":second,"model":"m2","vision":true}})).is_err());
        s.set(&json!({"ai":{"keys":{"custom":"replacement"}}})).unwrap();
        assert_eq!(s.ai_config().1.as_deref(), Some("replacement"));
        s.set(&json!({"ai":{"baseUrl":second,"model":"m2","vision":true}})).unwrap();
        s.set(&json!({"ai":{"keys":{"custom":null}}})).unwrap();
        assert!(!s.ai_config().0.vision);
        assert!(s.ai_config().1.is_none());
    }

    #[test]
    fn invalid_settings_and_failed_writes_do_not_reassign_keys() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        assert!(s.set(&json!({"ai":{"keys":{"custom":"invalid"}}})).is_err());
        assert!(s.set(&json!({"ai":{"baseUrl":"https://example.org?key=invalid"}})).is_err());
        s.set(&json!({"ai":{"baseUrl":"https://example.org","model":"m","keys":{"custom":"original"}}})).unwrap();
        let previous = s.ai_config();
        std::fs::create_dir(s.file.with_extension(format!("tmp{}", std::process::id()))).unwrap();
        assert!(s.set(&json!({"ai":{"baseUrl":"https://other.example.org","keys":{"custom":"new"}}})).is_err());
        assert_eq!(s.ai_config(), previous);
        std::fs::write(&s.secrets_file, b"{").unwrap();
        assert!(s.set(&json!({"ai":{"keys":{"custom":"new"}}})).is_err());
        assert_eq!(std::fs::read(&s.secrets_file).unwrap(), b"{");
    }

    #[test]
    fn secrets_only_replace_the_owned_file() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        let other = s.secrets_file.with_extension(format!("tmp{}", std::process::id()));
        std::fs::write(&other, b"keep").unwrap();
        s.save_secrets(&Secrets::default()).unwrap();
        assert_eq!(std::fs::read(other).unwrap(), b"keep");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(s.secrets_file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn merge_mask_and_keys_stay_hidden() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        assert_eq!(s.view()["ai"]["provider"], "custom");
        assert_eq!(
            s.view()["preview"],
            json!({"keepPitch": true, "scrubAudio": true, "proxyOn": true, "proxySize": 540, "finePreview": true})
        );
        assert!(
            !s.set(&json!({"preview": {"scrubAudio": false}})).unwrap()["preview"]["scrubAudio"]
                .as_bool()
                .unwrap()
        );
        assert!(s.load().preview.keep_pitch && !s.load().preview.scrub_audio);
        s.set(&json!({"shop": {"name": "星河租车"}})).unwrap();
        assert_eq!(s.load().shop.name.as_deref(), Some("星河租车"));
        let v = s.set(&json!({"ai": {"provider": "custom", "baseUrl": "https://example.org/v1", "thinking": true, "keys": {"custom": "sk-abcdefgh1234"}}, "ui": {"theme": "dark"}})).unwrap();
        assert_eq!(v["ai"]["provider"], "custom");
        assert_eq!(v["ai"]["keys"]["custom"], "sk-…1234");
        assert_eq!(v["ui"]["theme"], "dark");
        assert!(!std::fs::read_to_string(t.path().join("settings.json"))
            .unwrap()
            .contains("abcdefgh"));
        assert_eq!(s.secrets().keys["custom"], "sk-abcdefgh1234");
        let v = s
            .set(&json!({"ui": {"theme": null}, "ai": {"keys": {"custom": null}}}))
            .unwrap();
        assert!(v["ui"].as_object().unwrap().is_empty());
        assert!(v["ai"]["keys"].as_object().unwrap().is_empty());
        assert_eq!(
            s.set(&json!({"ai": {"provider": "legacy"}}))
                .unwrap_err()
                .code,
            "invalid"
        );
        assert_eq!(
            s.set(&json!({"ai": {"keys": {"evil": "x"}}}))
                .unwrap_err()
                .code,
            "invalid"
        );
        let e = s.set(&json!({"export": {"qualty": "high"}})).unwrap_err();
        assert!(e.message.contains("export.qualty"), "{e:?}");
        assert!(s.set(&json!({"preview": {"keep_pitch": false}})).is_err());
        assert!(s.set(&json!({"nope": 1})).is_err());
        assert_eq!(s.load().export.quality, crate::export::Quality::Normal, "报错的改动一项都没存");
        for bad in [json!({"export": {"quality": "higher"}}), json!({"export": {"codec": "vp9"}}), json!({"ai": {"provider": "Custom"}})] {
            assert!(s.set(&bad).unwrap_err().message.contains("设置不对"), "{bad}");
        }
        s.set(&json!({"export": {"quality": "high"}, "ui": {"anything": {"deep": 1}}})).unwrap();
        assert_eq!(s.load().export.quality, crate::export::Quality::High);
        assert_eq!(s.view()["export"]["quality"], "high");
        let v = s.set(&json!({"cloneVoice": {"home": "/a/local", "voices": "/a/声音库"}})).unwrap();
        assert_eq!(v["cloneVoice"], json!({"home": "/a/local", "voices": "/a/声音库"}));
        assert!(s.set(&json!({"cloneVoice": {"hom": "/x"}})).is_err(), "写错名字报错");
        s.set(&json!({"cloneVoice": {"voices": null}})).unwrap();
        assert_eq!(s.load().clone_voice.unwrap().voices, None);
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        #[cfg(unix)]
        assert_eq!(
            std::fs::metadata(t.path().join("secrets.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
}
