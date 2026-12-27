
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Archive {
    Plain,
    TarBz2,
    Zip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct License {
    pub spdx: String,
    pub url: String,
    #[serde(default)]
    pub file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSpec {
    pub url: String,
    #[serde(default)]
    pub mirrors: Vec<String>,
    pub size: u64,
    pub sha256: String,
    pub archive: Archive,
    #[serde(default)]
    pub strip_prefix: bool,
    #[serde(default)]
    pub dest: String,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub unpacked: Vec<Unpacked>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Unpacked {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

impl FileSpec {
    pub fn skipped_online(&self) -> bool {
        self.optional && self.url.is_empty()
    }

    pub fn offline_only(&self) -> bool {
        !self.optional && self.url.is_empty()
    }
}

pub(crate) fn is_safe_rel(s: &str) -> bool {
    !s.starts_with(['/', '\\'])
        && !s.contains(':')
        && s.split(['/', '\\']).all(|seg| seg != "..")
        && std::path::Path::new(s).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_safe_name(s: &str) -> bool {
    !s.is_empty() && s != "." && is_safe_rel(s)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub version: String,
    pub features: Vec<String>,
    pub license: License,
    #[serde(default)]
    pub os: Vec<String>,
    pub installed_size: u64,
    pub files: Vec<FileSpec>,
}

impl Pack {
    pub fn supports_current_os(&self) -> bool {
        self.os.is_empty() || self.os.iter().any(|o| o == std::env::consts::OS)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorRule {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub schema: u32,
    #[serde(default)]
    pub mirrors: Vec<MirrorRule>,
    pub packs: Vec<Pack>,
}

impl Catalog {
    pub fn builtin() -> Catalog {
        Catalog::from_json(include_str!("../catalog.json")).expect("内置目录必须合法")
    }

    pub fn from_json(s: &str) -> Result<Catalog> {
        let c: Catalog = serde_json::from_str(s).map_err(|e| Error::Catalog(e.to_string()))?;
        let mut seen = std::collections::HashSet::new();
        for p in &c.packs {
            if !seen.insert(&p.id) {
                return Err(Error::Catalog(format!("编号重复：{}", p.id)));
            }
            if p.id.is_empty() || p.id.contains(['/', '\\']) || p.id.starts_with('.') || p.version.contains(['/', '\\']) || p.version.starts_with('.') {
                return Err(Error::Catalog(format!("编号或版本不合法：{} {}", p.id, p.version)));
            }
            if p.files.is_empty() {
                return Err(Error::Catalog(format!("{} 没有文件", p.id)));
            }
            for f in &p.files {
                if !is_sha256(&f.sha256) || !f.unpacked.iter().all(|u| is_sha256(&u.sha256)) {
                    return Err(Error::Catalog(format!("{} 的 sha256 格式不对", p.id)));
                }
                if !is_safe_rel(&f.dest) {
                    return Err(Error::Catalog(format!("{} 的目标路径不合法：{}", p.id, f.dest)));
                }
                if f.archive == Archive::Plain && f.dest.is_empty() && !f.url.is_empty() && !is_safe_name(f.url.rsplit('/').next().unwrap_or("")) {
                    return Err(Error::Catalog(format!("{} 的原样文件没写 dest，网址最后一段又不能当文件名：{}", p.id, f.url)));
                }
            }
        }
        Ok(c)
    }

    pub fn get(&self, id: &str) -> Result<&Pack> {
        self.packs.iter().find(|p| p.id == id).ok_or_else(|| Error::UnknownPack(id.into()))
    }

    pub fn packs_for_feature(&self, feature: &str) -> Vec<&Pack> {
        self.packs.iter().filter(|p| p.supports_current_os() && p.features.iter().any(|f| f == feature)).collect()
    }

    pub fn urls_for(&self, f: &FileSpec) -> Vec<String> {
        let mut v = vec![f.url.clone()];
        v.extend(f.mirrors.iter().cloned());
        for r in &self.mirrors {
            if let Some(rest) = f.url.strip_prefix(&r.from) {
                v.push(format!("{}{}", r.to, rest));
            }
        }
        v
    }
}
