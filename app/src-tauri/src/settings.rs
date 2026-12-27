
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
