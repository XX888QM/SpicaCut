use crate::{MediaError, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    pub fn locate(bundled: Option<&Path>) -> Result<Tools> {
        Ok(Tools { ffmpeg: find("ffmpeg", bundled)?, ffprobe: find("ffprobe", bundled)? })
    }

    pub(crate) fn ffmpeg(&self) -> Command {
        let mut c = Command::new(&self.ffmpeg);
        c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
        c
    }
}

fn find(name: &str, bundled: Option<&Path>) -> Result<PathBuf> {
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path_dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    bundled
        .map(Path::to_path_buf)
        .into_iter()
        .chain(path_dirs)
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from))
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
        .ok_or_else(|| MediaError::NotFound(name.into()))
}
