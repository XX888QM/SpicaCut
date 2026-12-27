
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::fs;
use yunxin_core::{Error, ErrorCode, Project, Reporter, Result};
use yunxin_export::install_new;

pub const MANIFEST: &str = ".yunxin-media.json";
const APP: &str = "SpicaCut";

#[derive(Default, Serialize, Deserialize)]
struct Manifest {
    app: String,
    files: BTreeMap<String, Rec>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Rec {
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    src: Option<PathBuf>,
    #[serde(default)]
    src_size: u64,
    #[serde(default)]
    src_mtime: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clip: Option<String>,
    size: u64,
    mtime: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inode: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
struct Stamp(u64, u64, Option<u64>);

fn target_stamp(p: &Path) -> Option<Stamp> {
    let m = fs::symlink_metadata(p).ok().filter(|m| m.is_file())?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
    #[cfg(unix)]
    let inode = Some(std::os::unix::fs::MetadataExt::ino(&m));
    #[cfg(not(unix))]
    let inode = None;
    Some(Stamp(m.len(), t, inode))
}

impl Rec {
    fn matches(&self, p: &Path) -> bool {
        target_stamp(p).is_some_and(|Stamp(size, time, inode)| {
            self.size == size && self.mtime == time && (self.inode.is_none() || self.inode == inode)
        })
    }
}

fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
    Some((m.len(), t))
}

fn read_manifest(dir: &Path) -> Option<Manifest> {
    let path = dir.join(MANIFEST);
    target_stamp(&path)?;
    let m: Manifest = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    (matches!(m.app.as_str(), APP | "云鑫剪辑") && m.files.keys().all(|name| Path::new(name).file_name().is_some_and(|n| n == name.as_str()) && name != MANIFEST)).then_some(m)
}

pub fn usable(dir: &Path) -> bool {
    !dir.is_symlink() && (!dir.exists() || read_manifest(dir).is_some() || std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()))
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    if stamp(a).map(|s| s.0) != stamp(b).map(|s| s.0) {
        return false;
    }
    let (Ok(mut x), Ok(mut y)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut p, mut q) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = match x.read(&mut p) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if n == 0 {
            return true;
        }
        if y.read_exact(&mut q[..n]).is_err() || p[..n] != q[..n] {
            return false;
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub struct Folder {
    pub dir: PathBuf,
    created: bool,
    manifest: Manifest,
    original: Option<Stamp>,
    _lock: fs::File,
    staging: PathBuf,
    staged: Vec<(PathBuf, String, Rec)>,
    used: HashSet<String>,
    copies: BTreeMap<PathBuf, PathBuf>,
    pub copied: usize,
    pub reused: usize,
}

impl Folder {
    pub fn open(dir: &Path) -> Result<Folder> {
        let io = |e: std::io::Error| Error::new(ErrorCode::Io, format!("建素材文件夹失败：{}（{e}）", dir.display()));
        if dir.is_symlink() {
            return Err(Error::invalid(format!("素材文件夹是符号链接，换个位置再导：{}", dir.display())));
        }
        let created = !dir.exists();
        if created {
            fs::create_dir(dir).map_err(io)?;
        }
        let lock = fs::File::open(dir).map_err(io)?;
        lock.try_lock().map_err(|e| Error::new(ErrorCode::Io, format!("素材文件夹暂时锁不住：{}（{e}）", dir.display())))?;
        let original = target_stamp(&dir.join(MANIFEST));
        let manifest = if let Some(m) = read_manifest(dir) {
            m
        } else if fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()) {
            Manifest { app: APP.into(), ..Default::default() }
        } else {
            return Err(Error::invalid(format!("「{}」已经有了，里面的东西不是SpicaCut放的，不碰它：换个工程名再导，或者把它挪走", dir.display())));
        };
        let staging = dir.join(format!(".SpicaCut正在导-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
        if let Err(e) = std::fs::create_dir(&staging) {
            if created {
                let _ = std::fs::remove_dir(dir);
            }
            return Err(io(e));
        }
        Ok(Folder { dir: dir.to_path_buf(), created, manifest, original, _lock: lock, staging, staged: Vec::new(), used: HashSet::new(), copies: BTreeMap::new(), copied: 0, reused: 0 })
    }

    fn clash(&self, name: &str) -> Error {
        Error::invalid(format!(
            "「{}」文件夹里已经有一个「{name}」，不是SpicaCut放的、跟这次要放的不一样，不盖它：把它挪走，或者换个工程名再导",
            file_name(&self.dir)
        ))
    }

    pub fn place_copy(&mut self, src: &Path) -> Result<Option<PathBuf>> {
        if let Some(path) = self.copies.get(src) {
            return Ok(Some(path.clone()));
        }
        let at = self.copy_once(src)?;
        if let Some(path) = &at {
            self.copies.insert(src.to_path_buf(), path.clone());
        }
        Ok(at)
    }

    fn copy_once(&mut self, src: &Path) -> Result<Option<PathBuf>> {
        let Some((src_size, src_mtime)) = stamp(src) else { return Ok(None) };
        let name = file_name(src);
        let (stem, ext) = match name.rsplit_once('.') {
            Some((a, b)) if !a.is_empty() => (a.to_string(), format!(".{b}")),
            _ => (name.clone(), String::new()),
        };
        let mine: Vec<String> = self.manifest.files.iter().filter(|(_, r)| r.kind == "copy" && r.src.as_deref() == Some(src)).map(|(n, _)| n.clone()).collect();
        let fresh = (1..).map(|i| if i == 1 { name.clone() } else { format!("{stem} ({i}){ext}") });
        for n in mine.into_iter().chain(fresh) {
            if n == MANIFEST || self.used.contains(&n) {
                continue;
            }
            let at = self.dir.join(&n);
            if at.is_symlink() { return Err(self.clash(&n)); }
            let rec = self.manifest.files.get(&n).cloned();
            match rec {
                Some(r) if r.kind == "copy" && r.src.as_deref() == Some(src) => {
                    if at.exists() && !r.matches(&at) {
                        return Err(self.clash(&n));
                    }
                    if (r.src_size, r.src_mtime) == (src_size, src_mtime) && at.exists() {
                        self.used.insert(n);
                        self.reused += 1;
                        return Ok(Some(at));
                    }
                    return self.stage_copy(src, n, (src_size, src_mtime)).map(Some);
                }
                Some(_) => continue,
                None if at.exists() => {
                    if same_bytes(src, &at) {
                        self.used.insert(n);
                        self.reused += 1;
                        return Ok(Some(at));
                    }
                    return Err(self.clash(&n));
                }
                None => return self.stage_copy(src, n, (src_size, src_mtime)).map(Some),
            }
        }
        unreachable!("名字是数不完的")
    }

    fn stage_copy(&mut self, src: &Path, name: String, (src_size, src_mtime): (u64, u64)) -> Result<PathBuf> {
        let tmp = self.staging.join(format!("{}{}", self.staged.len(), name));
        std::fs::copy(src, &tmp).map_err(|e| Error::new(ErrorCode::Io, format!("拷素材失败：{} → {}（{e}）", src.display(), tmp.display())))?;
        let rec = Rec { kind: "copy".into(), src: Some(src.to_path_buf()), src_size, src_mtime, clip: None, size: 0, mtime: 0, inode: None };
        self.used.insert(name.clone());
        self.staged.push((tmp, name.clone(), rec));
        self.copied += 1;
        Ok(self.dir.join(name))
    }

    pub fn place_drawn(&mut self, clip: &str, final_path: &Path) -> Result<PathBuf> {
        let name = file_name(final_path);
        if final_path.parent() != Some(self.dir.as_path()) || name.is_empty() || name == MANIFEST || self.used.contains(&name) || final_path.is_symlink() {
            return Err(self.clash(&name));
        }
        match self.manifest.files.get(&name) {
            Some(r) if r.kind == "drawn" && r.clip.as_deref() == Some(clip) && (!final_path.exists() || r.matches(final_path)) => {}
            Some(_) => return Err(self.clash(&name)),
            None if final_path.exists() => return Err(self.clash(&name)),
            None => {}
        }
        let tmp = self.staging.join(format!("{}{}", self.staged.len(), name));
        let rec = Rec { kind: "drawn".into(), src: None, src_size: 0, src_mtime: 0, clip: Some(clip.into()), size: 0, mtime: 0, inode: None };
        self.used.insert(name.clone());
        self.staged.push((tmp.clone(), name, rec));
        Ok(tmp)
    }

    pub fn mix_stems(&mut self, p: &Project, dir: &Path, timeline: Option<usize>, r: &Reporter) -> Result<Vec<(String, PathBuf)>> {
        let mut files = Vec::new();
        for (stem, q) in yunxin_export::audio_stems(p) {
            r.check()?;
            let base = timeline.map_or_else(|| stem.to_owned(), |n| format!("{n} {stem}"));
            let name = (1..).map(|i| if i == 1 { format!("{base}.wav") } else { format!("{base} ({i}).wav") })
                .find(|n| !self.used.contains(n) && !self.manifest.files.get(n).is_some_and(|f| f.kind != "drawn")).unwrap();
            let file = self.dir.join(name);
            let target = self.place_drawn(&format!("stem-{stem}"), &file)?;
            yunxin_export::export_project_audio(&q, dir, yunxin_export::AudioFormat::Wav, &target, r).map_err(|e| match e {
                yunxin_export::ExportError::Cancelled => Error::new(ErrorCode::Cancelled, "已停止"),
                e => Error::new(ErrorCode::Io, format!("「{stem}」那轨声音没混出来：{e}")),
            })?;
            files.push((stem.to_owned(), file));
        }
        Ok(files)
    }

    pub fn commit(mut self) -> Result<()> {
        let io = |p: &Path, e: std::io::Error| Error::new(ErrorCode::Io, format!("放进素材文件夹失败：{}（{e}）", p.display()));
        let mut undo: Vec<(PathBuf, Option<PathBuf>, Option<Stamp>)> = Vec::new();
        let done = (|| -> Result<()> {
            for (tmp, name, mut rec) in std::mem::take(&mut self.staged) {
                let to = self.dir.join(&name);
                if to.exists() || to.is_symlink() {
                    let Some(previous) = self.manifest.files.get(&name).filter(|old| old.matches(&to)) else {
                        return Err(self.clash(&name));
                    };
                    let backup = self.staging.join(format!(".old-{}", undo.len()));
                    fs::rename(&to, &backup).map_err(|e| io(&to, e))?;
                    undo.push((to.clone(), Some(backup.clone()), None));
                    if !previous.matches(&backup) {
                        return Err(self.clash(&name));
                    }
                } else {
                    undo.push((to.clone(), None, None));
                }
                install_new(&tmp, &to).map_err(|e| io(&to, e))?;
                let stamp = target_stamp(&to).ok_or_else(|| self.clash(&name))?;
                undo.last_mut().unwrap().2 = Some(stamp);
                Stamp(rec.size, rec.mtime, rec.inode) = stamp;
                self.manifest.files.insert(name, rec);
            }
            let tmp = self.staging.join(MANIFEST);
            let to = self.dir.join(MANIFEST);
            let bytes = serde_json::to_vec_pretty(&self.manifest).map_err(|e| Error::new(ErrorCode::Io, format!("素材清单序列化失败：{e}")))?;
            fs::write(&tmp, bytes).map_err(|e| io(&tmp, e))?;
            if self.original.is_none() {
                install_new(&tmp, &to).map_err(|e| io(&to, e))
            } else if target_stamp(&to) == self.original {
                fs::rename(&tmp, &to).map_err(|e| io(&to, e))
            } else {
                Err(self.clash(MANIFEST))
            }
        })();
        if let Err(e) = done {
            let mut restored = true;
            for (to, backup, installed) in undo.into_iter().rev() {
                if installed.is_some() && to.exists() && (target_stamp(&to) != installed || fs::remove_file(&to).is_err()) {
                    restored = false;
                    continue;
                }
                if let Some(old) = backup {
                    if to.exists() || to.is_symlink() || fs::rename(&old, &to).is_err() {
                        restored = false;
                    }
                }
            }
            if !restored {
                return Err(Error::new(ErrorCode::Io, format!("{}；恢复原文件时发生冲突，备份保留在 {}", e.message, self.staging.display())));
            }
            self.abort();
            return Err(e);
        }
        let _ = fs::remove_dir_all(&self.staging);
        Ok(())
    }

    pub fn abort(self) {
        let _ = std::fs::remove_dir_all(&self.staging);
        if self.created {
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
}
