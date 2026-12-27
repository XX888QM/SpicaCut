
use crate::session::{media_err, Session};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use yunxin_core::{Reporter, Result};

const DIR: &str = ".yunxin/proxy";
pub const BIG: u32 = 1080;

pub fn proxy_file(dir: &Path, file: &Path) -> Result<PathBuf> {
    proxy_file_at(dir, file, 540)
}

pub fn proxy_file_at(dir: &Path, file: &Path, size: u32) -> Result<PathBuf> {
    if !matches!(size, 540 | 720 | 1080) {
        return Err(yunxin_core::Error::invalid("代理短边只能选 540、720 或 1080"));
    }
    let key = yunxin_media::file_key(file).map_err(|e| crate::session::io_err(format!("读不了 {}", file.display()), e))?;
    let name = if size == 540 { format!("{key}.mp4") } else { format!("{key}-{size}p.mp4") };
    Ok(dir.join(DIR).join(name))
}

pub fn make_proxies(tools: &yunxin_media::Tools, dir: &Path, rels: &[String], r: &Reporter) -> Result<Vec<String>> {
    make_proxies_at(tools, dir, rels, r, 540)
}

pub fn make_proxies_at(tools: &yunxin_media::Tools, dir: &Path, rels: &[String], r: &Reporter, size: u32) -> Result<Vec<String>> {
    let opts = yunxin_media::ProxyOpts { short_side: size, ..Default::default() };
    let mut made = Vec::new();
    for (i, rel) in rels.iter().enumerate() {
        r.check()?;
        let file = dir.join(rel);
        let Ok(info) = yunxin_media::probe(tools, &file) else { continue };
        let Some(v) = info.video.as_ref().filter(|_| info.kind == yunxin_media::MediaKind::Video) else { continue };
        let (w, h) = v.display_size();
        let dst = proxy_file_at(dir, &file, size)?;
        if w.min(h) <= BIG || yunxin_media::proxy_ready(tools, &dst) {
            continue;
        }
        std::fs::create_dir_all(dir.join(DIR)).map_err(|e| crate::session::io_err("建不了代理文件夹", e))?;
        let stop = AtomicBool::new(false);
        let n = rels.len() as u64;
        yunxin_media::make_proxy(tools, &file, &dst, &opts, &stop, |f| {
            if r.is_cancelled() {
                stop.store(true, Ordering::Relaxed);
            }
            r.report("低清代理", i as u64 * 100 + (f * 100.0) as u64, n * 100, rel);
        })
        .map_err(media_err)?;
        made.push(rel.clone());
    }
    Ok(made)
}

impl Session {
    pub fn proxy_of(&self, rel: &str) -> Option<PathBuf> {
        let path = proxy_file_at(&self.dir, &self.abs(rel), self.config.proxy_size.unwrap_or(540)).ok()?;
        yunxin_media::proxy_ready(&self.tools().ok()?, &path).then_some(path)
    }

    pub fn make_proxies(&self, rels: &[String], r: &Reporter) -> Result<Vec<String>> {
        make_proxies_at(&self.tools()?, &self.dir, rels, r, self.config.proxy_size.unwrap_or(540))
    }

    pub(crate) fn proxies_later(&self, rels: &[String]) {
        let Ok(tools) = self.tools() else { return };
        let (dir, rels, job) = (self.dir.clone(), rels.to_vec(), self.proxy_job.0.clone());
        let size = self.config.proxy_size.unwrap_or(540);
        std::thread::spawn(move || {
            let _ = make_proxies_at(&tools, &dir, &rels, &job, size);
        });
    }
}

pub(crate) struct Job(pub(crate) Reporter);
impl Default for Job {
    fn default() -> Self {
        Job(Reporter::silent())
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
