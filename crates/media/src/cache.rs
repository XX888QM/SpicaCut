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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_stable_and_content_based() {
        let dir = std::env::temp_dir().join(format!("yx-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        std::fs::write(&a, vec![7u8; 300_000]).unwrap();
        std::fs::write(&b, vec![7u8; 300_000]).unwrap();
        let mut other = vec![7u8; 300_000];
        other[299_999] = 8;
        std::fs::write(&c, other).unwrap();
        assert_eq!(file_key(&a).unwrap(), file_key(&b).unwrap());
        assert_ne!(file_key(&a).unwrap(), file_key(&c).unwrap());
        assert_eq!(file_key(&a).unwrap().len(), 16);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn part_paths_never_repeat() {
        let dst = Path::new("/tmp/yx-cache/thumb/a.jpg");
        let (a, b) = (part_path(dst), part_path(dst));
        assert_ne!(a, b);
        for p in [&a, &b] {
            assert_eq!(p.parent(), dst.parent());
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            assert!(name.starts_with(".a.jpg.") && name.ends_with(".part"), "{name}");
        }
        let all: Vec<PathBuf> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| s.spawn(|| (0..50).map(|_| part_path(dst)).collect::<Vec<_>>())).collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let uniq: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(uniq.len(), all.len());
    }
}

#[cfg(test)]
mod props_av_media_audio {
    use super::*;
    use std::collections::HashSet;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn part_paths_are_unique_for_any_target_and_thread_count() {
        let names = ["a.jpg", "波形 1.peaks", "x", "a.b.c.d", "it's \"q\".png", "文件.tar.gz", ".hidden", &"长".repeat(60)];
        let dir = std::env::temp_dir().join(format!("yx-props-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        for seed in 1..=60u64 {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let name = names[r.below(names.len())];
            let dst = dir.join("cache").join("thumb").join(name);
            let (threads, per) = (1 + r.below(12), 1 + r.below(60));
            let all: Vec<PathBuf> = std::thread::scope(|s| {
                let hs: Vec<_> = (0..threads).map(|_| s.spawn(|| (0..per).map(|_| part_path(&dst)).collect::<Vec<_>>())).collect();
                hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
            });
            assert_eq!(all.len(), threads * per);
            for p in &all {
                let fname = p.file_name().unwrap().to_string_lossy().into_owned();
                let ctx = format!("seed {seed}: dst={name} -> {fname}");
                assert_eq!(p.parent(), dst.parent(), "{ctx}");
                assert!(fname.starts_with('.') && fname.ends_with(".part") && fname.contains(name) && p != &dst, "{ctx}");
                assert!(seen.insert(p.clone()), "{ctx}：和之前某次拿到的重名（线程 {threads} × {per}）");
            }
        }
        std::fs::create_dir_all(dir.join("disk")).unwrap();
        let dst = dir.join("disk").join("a.jpg");
        let failures: usize = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        (0..100)
                            .filter(|_| std::fs::OpenOptions::new().write(true).create_new(true).open(part_path(&dst)).is_err())
                            .count()
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(failures, 0, "多线程同时建临时文件撞名了 {failures} 次");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
