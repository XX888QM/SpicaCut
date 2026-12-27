use super::protocol::*;
use crate::dirs::now_ms;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

fn invalid() -> io::Error {
    io::Error::other("协作目录不可用")
}

pub(super) fn check(dir: &Path) -> io::Result<()> {
    if dir.canonicalize()? != dir || !dir.symlink_metadata()?.is_dir() {
        return Err(invalid());
    }
    Ok(())
}

fn mkdir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new().mode(0o700).create(dir)
}

pub(super) fn create(data: &Path, name: &str) -> io::Result<PathBuf> {
    let base = data.canonicalize()?.join("mep");
    if !base.try_exists()? {
        mkdir(&base)?;
    }
    check(&base)?;
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700))?;
    let root = base.join(name);
    mkdir(&root)?;
    for d in ["requests", "results", "looks", "docs"] {
        mkdir(&root.join(d))?;
    }
    write(&root.join("README.md"), ENTRY.as_bytes(), false)?;
    write(&root.join("docs/timeline.md"), GUIDE.as_bytes(), false)?;
    write(&root.join("mep.json"), &serde_json::to_vec(&manifest())?, false)?;
    Ok(root)
}

pub(super) fn write(path: &Path, bytes: &[u8], once: bool) -> io::Result<()> {
    let dir = path.parent().ok_or_else(invalid)?;
    check(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    check(dir)?;
    if once {
        tmp.persist_noclobber(path)
    } else {
        tmp.persist(path)
    }
    .map_err(|e| e.error)?;
    Ok(())
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    check(path.parent().ok_or_else(invalid)?)?;
    let m = path.symlink_metadata()?;
    if !m.is_file() || m.nlink() != 1 || m.len() > MAX_BYTES {
        return Err(invalid());
    }
    let f = File::open(path)?;
    let got = f.metadata()?;
    if (m.dev(), m.ino()) != (got.dev(), got.ino()) {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    f.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    Ok(bytes)
}

pub(super) fn take(root: &Path, id: &str) -> io::Result<Vec<u8>> {
    let requests = root.join("requests");
    let path = requests.join(format!("{id}.json"));
    let input = read(&path);
    check(&requests)?;
    fs::remove_file(path)?;
    input
}

pub(super) fn ordered(dir: &Path) -> io::Result<Vec<String>> {
    check(dir)?;
    let mut list = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let filename = entry.file_name();
        let Some(id) = filename.to_str().and_then(|s| s.strip_suffix(".json")) else {
            continue;
        };
        let Ok(m) = entry.path().symlink_metadata() else { continue };
        if m.is_dir() || !valid_id(id) {
            continue;
        }
        list.push((m.ctime(), m.ctime_nsec(), id.to_owned()));
    }
    list.sort_unstable();
    Ok(list.into_iter().map(|v| v.2).collect())
}

pub(super) fn receipt(root: &Path, id: &str, value: &Value) -> io::Result<()> {
    let dir = root.join("results");
    write(&dir.join(format!("{id}.json")), &serde_json::to_vec(value)?, true)?;
    let ids = ordered(&dir)?;
    let looks = root.join("looks");
    for old in ids.iter().filter(|old| *old != id).take(ids.len().saturating_sub(KEPT)) {
        check(&dir)?;
        fs::remove_file(dir.join(format!("{old}.json")))?;
        if check(&looks).is_ok() {
            for i in 0..12 {
                let _ = fs::remove_file(looks.join(format!("{old}-{i}.png")));
            }
        }
    }
    Ok(())
}

pub(super) fn close_pending(root: &Path, rev: &str, key: Option<&str>) {
    let dir = root.join("requests");
    for id in ordered(&dir).unwrap_or_default() {
        if check(&dir).is_err() {
            break;
        }
        let _ = fs::remove_file(dir.join(format!("{id}.json")));
        if !key.is_some_and(|k| id.contains(k)) {
            let _ = receipt(root, &id, &failure(&id, rev, issue("order_closed")));
        }
    }
}

pub(super) fn redact(root: &Path) {
    if check(root).is_err() {
        return;
    }
    let _ = fs::remove_file(root.join("project.json"));
    let looks = root.join("looks");
    if check(&looks).is_ok() {
        if let Ok(items) = fs::read_dir(looks) {
            for entry in items.flatten() {
                if entry.path().extension().is_some_and(|v| v == "png") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

pub(crate) fn recover(data: &Path) {
    let Ok(data) = data.canonicalize() else { return };
    let base = data.join("mep");
    if check(&base).is_err() {
        return;
    }
    let Ok(list) = fs::read_dir(base) else { return };
    for entry in list.flatten() {
        let root = entry.path();
        if !entry
            .file_name()
            .to_str()
            .is_some_and(|s| s.strip_prefix("o-").is_some_and(valid_revision))
        {
            continue;
        }
        if root.symlink_metadata().is_ok_and(|m| m.is_dir()) && retire(&root) == Some(false) {
            let _ = fs::remove_dir_all(&root);
        }
    }
}

pub(super) fn retire(root: &Path) -> Option<bool> {
    let path = root.join("status.json");
    let old = read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())?;
    if old["mep"] != 1 {
        return None;
    }
    if old["state"] == "offline" {
        return Some(false);
    }
    let rev = old["revision"].as_str().filter(|s| valid_revision(s))?;
    if let Some(id) = old["working"]["id"].as_str().filter(|s| valid_id(s)) {
        let _ = receipt(root, id, &failure(id, rev, issue("interrupted")));
    }
    close_pending(root, rev, None);
    redact(root);
    let status = json!({"mep":1,"state":"offline","order":null,"revision":rev,"alive":now_ms()});
    write(&path, status.to_string().as_bytes(), false).is_ok().then_some(true)
}
