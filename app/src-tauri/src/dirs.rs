
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Dirs {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub projects: PathBuf,
    pub trash: PathBuf,
    pub exports: PathBuf,
}

impl Dirs {
    pub fn new(data: PathBuf, cache: PathBuf, movies: &Path) -> Dirs {
        Dirs {
            data,
            cache,
            projects: movies.join("Projects"),
            trash: movies.join("最近删除"),
            exports: movies.join("导出"),
        }
    }

    pub fn standard(data: PathBuf, cache: PathBuf) -> Dirs {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let name = if cfg!(debug_assertions) {
            "云鑫剪辑RS-dev"
        } else {
            "云鑫剪辑RS"
        };
        Dirs::new(data, cache, &home.join("Movies").join(name))
    }

    pub fn create(&self) -> std::io::Result<()> {
        for d in [
            &self.data,
            &self.cache,
            &self.projects,
            &self.trash,
            &self.exports,
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
