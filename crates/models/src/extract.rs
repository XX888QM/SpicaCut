
use crate::catalog::is_safe_rel;
use crate::{Archive, Error, FileSpec, Result, Unpacked};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use tokio_util::sync::CancellationToken;

fn map_path(raw: &Path, spec: &FileSpec, out: &Path) -> Result<Option<PathBuf>> {
    if !is_safe_rel(&spec.dest) {
        return Err(Error::Extract(format!("目标路径不合法：{}", spec.dest)));
    }
    let mut parts = Vec::new();
    for c in raw.components() {
        match c {
            Component::Normal(p) => parts.push(p),
            Component::CurDir => {}
            _ => return Err(Error::Extract(format!("压缩包里有不安全的路径：{}", raw.display()))),
        }
    }
    if spec.strip_prefix && !parts.is_empty() {
        parts.remove(0);
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let rel: PathBuf = parts.into_iter().collect();
    if !spec.include.is_empty() && !spec.include.iter().any(|i| rel.starts_with(i)) {
        return Ok(None);
    }
    if spec.exclude.iter().any(|e| rel.starts_with(e)) {
        return Ok(None);
    }
    Ok(Some(out.join(&spec.dest).join(rel)))
}

fn check(cancel: &CancellationToken) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) fn extract(src: &Path, spec: &FileSpec, out: &Path, cancel: &CancellationToken) -> Result<()> {
    match spec.archive {
        Archive::Plain => {
            let name = if spec.dest.is_empty() { spec.url.rsplit('/').next().unwrap_or("file") } else { &spec.dest };
            let to = out.join(name);
            if to.strip_prefix(out).map_or(true, |r| r.as_os_str().is_empty() || r.components().any(|c| !matches!(c, Component::Normal(_)))) {
                return Err(Error::Extract(format!("目标路径不合法：{name}")));
            }
            if let Some(p) = to.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(src, &to)?;
        }
        Archive::TarBz2 => {
            let f = io::BufReader::new(fs::File::open(src)?);
            let mut ar = tar::Archive::new(bzip2::read::BzDecoder::new(f));
            for e in ar.entries().map_err(|e| Error::Extract(e.to_string()))? {
                check(cancel)?;
                let mut e = e.map_err(|e| Error::Extract(e.to_string()))?;
                let raw = e.path().map_err(|e| Error::Extract(e.to_string()))?.into_owned();
                let ty = e.header().entry_type();
                if !(ty.is_file() || ty.is_dir()) {
                    return Err(Error::Extract(format!("不支持的条目类型（链接等）：{}", raw.display())));
                }
                let Some(to) = map_path(&raw, spec, out)? else { continue };
                if ty.is_dir() {
                    fs::create_dir_all(&to)?;
                } else {
                    if let Some(p) = to.parent() {
                        fs::create_dir_all(p)?;
                    }
                    e.unpack(&to).map_err(|e| Error::Extract(e.to_string()))?;
                }
            }
        }
        Archive::Zip => {
            let mut z = zip::ZipArchive::new(io::BufReader::new(fs::File::open(src)?)).map_err(|e| Error::Extract(e.to_string()))?;
            for i in 0..z.len() {
                check(cancel)?;
                let mut f = z.by_index(i).map_err(|e| Error::Extract(e.to_string()))?;
                let raw = f.enclosed_name().ok_or_else(|| Error::Extract(format!("压缩包里有不安全的路径：{}", f.name())))?;
                let Some(to) = map_path(&raw, spec, out)? else { continue };
                if f.is_dir() {
                    fs::create_dir_all(&to)?;
                    continue;
                }
                if let Some(p) = to.parent() {
                    fs::create_dir_all(p)?;
                }
                io::copy(&mut f, &mut fs::File::create(&to)?)?;
                #[cfg(unix)]
                if let Some(m) = f.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&to, fs::Permissions::from_mode(m & 0o777))?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn place_member(src: &Path, spec: &FileSpec, m: &Unpacked, out: &Path) -> Result<()> {
    let rel = Path::new(&spec.dest).join(&m.path);
    if m.path.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(Error::Extract(format!("目标路径不合法：{}", rel.display())));
    }
    let to = out.join(rel);
    if let Some(p) = to.parent() {
        fs::create_dir_all(p)?;
    }
    fs::copy(src, &to)?;
    Ok(())
}
