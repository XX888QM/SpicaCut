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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_dir_wins_and_missing_is_error() {
        let dir = std::env::temp_dir().join(format!("yx-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["ffmpeg", "ffprobe"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let t = Tools::locate(Some(&dir)).unwrap();
        assert_eq!(t.ffmpeg, dir.join("ffmpeg"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(find("no-such-tool-yx", None), Err(MediaError::NotFound(_))));
    }
}
