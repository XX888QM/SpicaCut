
use crate::{Catalog, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) type PackLock = Arc<tokio::sync::Mutex<()>>;

pub(crate) const MARKER: &str = ".installed.json";

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Marker {
    pub id: String,
    pub version: String,
    pub installed_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackStatus {
    Missing,
    Installed {
        version: String,
    },
    Outdated {
        installed: String,
        latest: String,
    },
}

#[derive(Debug, Clone)]
pub struct PackInfo {
    pub id: String,
    pub name: String,
    pub status: PackStatus,
    pub download_size: u64,
    pub size_on_disk: u64,
}

#[derive(Debug)]
pub struct Store {
    root: PathBuf,
    catalog: Catalog,
    locks: Mutex<HashMap<String, PackLock>>,
}

impl Store {
    pub fn open(root: impl Into<PathBuf>, catalog: Catalog) -> Result<Store> {
        let root = root.into();
        std::fs::create_dir_all(root.join("packs"))?;
        Ok(Store { root, catalog, locks: Mutex::new(HashMap::new()) })
    }

    pub(crate) fn pack_lock(&self, id: &str) -> PackLock {
        self.locks.lock().unwrap_or_else(|e| e.into_inner()).entry(id.to_string()).or_default().clone()
    }

    pub(crate) fn open_lock_file(&self, id: &str) -> Result<std::fs::File> {
        let dir = self.root.join(".locks");
        std::fs::create_dir_all(&dir)?;
        Ok(std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(format!("{id}.lock")))?)
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn pack_root_of(&self, id: &str) -> PathBuf {
        self.root.join("packs").join(id)
    }
    pub(crate) fn tmp_dir(&self, id: &str, version: &str) -> PathBuf {
        self.root.join(".tmp").join(format!("{id}-{version}"))
    }
    pub(crate) fn downloads_dir(&self, id: &str, version: &str) -> PathBuf {
        self.root.join(".downloads").join(format!("{id}-{version}"))
    }

    fn installed_versions(&self, id: &str) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(self.pack_root_of(id)) else { return vec![] };
        let mut v: Vec<String> = rd
            .flatten()
            .filter(|e| e.path().join(MARKER).is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        v.sort();
        v
    }

    pub fn status(&self, id: &str) -> Result<PackStatus> {
        let latest = &self.catalog.get(id)?.version;
        let have = self.installed_versions(id);
        Ok(if have.iter().any(|v| v == latest) {
            PackStatus::Installed { version: latest.clone() }
        } else if let Some(v) = have.last() {
            PackStatus::Outdated { installed: v.clone(), latest: latest.clone() }
        } else {
            PackStatus::Missing
        })
    }

    pub fn pack_dir(&self, id: &str) -> Result<PathBuf> {
        let latest = &self.catalog.get(id)?.version;
        let have = self.installed_versions(id);
        let v = if have.contains(latest) { latest } else { have.last().ok_or_else(|| Error::NotInstalled(id.into()))? };
        Ok(self.pack_root_of(id).join(v))
    }

    pub fn path_of(&self, id: &str, file: &str) -> Result<PathBuf> {
        let rel = Path::new(file);
        if rel.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err(Error::NotInstalled(format!("{id}/{file}（路径不合法）")));
        }
        let p = self.pack_dir(id)?.join(rel);
        if p.exists() {
            Ok(p)
        } else {
            Err(Error::NotInstalled(format!("{id}/{file}")))
        }
    }

    pub fn missing_for_feature(&self, feature: &str) -> Vec<String> {
        self.catalog
            .packs_for_feature(feature)
            .into_iter()
            .filter(|p| !matches!(self.status(&p.id), Ok(PackStatus::Installed { .. })))
            .map(|p| p.id.clone())
            .collect()
    }

    pub fn list(&self) -> Vec<PackInfo> {
        self.catalog
            .packs
            .iter()
            .map(|p| PackInfo {
                id: p.id.clone(),
                name: p.name.clone(),
                status: self.status(&p.id).unwrap_or(PackStatus::Missing),
                download_size: p.files.iter().filter(|f| !f.skipped_online()).map(|f| f.size).sum(),
                size_on_disk: dir_size(&self.pack_root_of(&p.id)),
            })
            .collect()
    }

    pub fn total_size(&self) -> u64 {
        dir_size(&self.root.join("packs"))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let pack = self.catalog.get(id)?;
        let lock = self.pack_lock(id);
        let _guard = lock.try_lock().map_err(|_| Error::Busy)?;
        let file = self.open_lock_file(id)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Err(Error::Busy),
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        for d in [self.pack_root_of(id), self.tmp_dir(id, &pack.version), self.downloads_dir(id, &pack.version)] {
            match std::fs::remove_dir_all(&d) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}
