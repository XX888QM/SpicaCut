use crate::Result;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const CHUNK: u64 = 64 * 1024;

pub fn file_key(path: &Path) -> Result<String> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let mut h = Fnv(0xcbf29ce484222325);
    h.feed(&len.to_le_bytes());
    let mut buf = vec![0u8; CHUNK as usize];
    for at in [0, len.saturating_sub(CHUNK) / 2, len.saturating_sub(CHUNK)] {
        f.seek(SeekFrom::Start(at))?;
        let n = f.read(&mut buf)?;
        h.feed(&buf[..n]);
    }
    Ok(format!("{:016x}", h.0))
}

struct Fnv(u64);
impl Fnv {
    fn feed(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ x as u64).wrapping_mul(0x100000001b3);
        }
    }
}

pub(crate) fn cache_path(cache_dir: &Path, kind: &str, name: &str) -> Result<PathBuf> {
    let dir = cache_dir.join(kind);
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(name))
}

pub(crate) fn part_path(dst: &Path) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dst.with_file_name(format!(".{name}.{}.{seq}.part", std::process::id()))
}
