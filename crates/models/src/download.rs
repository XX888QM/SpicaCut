
use crate::extract::{extract, place_member};
use crate::store::{Marker, MARKER};
use crate::{Error, FileSpec, Pack, PackStatus, Result, Store};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Downloading,
    Verifying,
    Extracting,
    Done,
}

#[derive(Debug, Clone)]
pub struct Progress {
    pub pack: String,
    pub phase: Phase,
    pub downloaded: u64,
    pub total: u64,
    pub speed_bps: u64,
    pub eta_secs: Option<u64>,
}

pub type ProgressFn = Arc<dyn Fn(&Progress) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct Options {
    pub retries: u32,
    pub backoff: Duration,
    pub stall_timeout: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Options { retries: 3, backoff: Duration::from_secs(1), stall_timeout: Duration::from_secs(30) }
    }
}

type FreeSpaceFn = Arc<dyn Fn(&Path) -> u64 + Send + Sync>;

pub struct Downloader {
    store: Arc<Store>,
    client: reqwest::Client,
    opts: Options,
    free_space: FreeSpaceFn,
}

struct Tracker {
    pack: String,
    total: u64,
    done: u64,
    session: u64,
    start: Instant,
    last: Instant,
    cb: ProgressFn,
}

impl Tracker {
    fn emit(&mut self, phase: Phase, force: bool) {
        if !force && self.last.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last = Instant::now();
        let secs = self.start.elapsed().as_secs_f64().max(0.001);
        let speed = (self.session as f64 / secs) as u64;
        let eta = (speed > 0).then(|| self.total.saturating_sub(self.done) / speed);
        (self.cb)(&Progress { pack: self.pack.clone(), phase, downloaded: self.done, total: self.total, speed_bps: speed, eta_secs: eta });
    }
    fn add(&mut self, n: u64) {
        self.done += n;
        self.session += n;
        self.emit(Phase::Downloading, false);
    }
}

enum Got {
    Whole(PathBuf),
    Members(Vec<PathBuf>),
    Skip,
}

enum Fail {
    Retry(Error),
    Stop(Error),
}

fn http(e: impl std::fmt::Display) -> Error {
    Error::Http(e.to_string())
}

impl Downloader {
    pub fn new(store: Arc<Store>) -> Downloader {
        Downloader::with_options(store, Options::default())
    }

    pub fn with_options(store: Arc<Store>, opts: Options) -> Downloader {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .user_agent("yunxin-models/0.1")
            .build()
            .expect("reqwest client");
        let free_space: FreeSpaceFn = Arc::new(|p| fs4::available_space(p).unwrap_or(u64::MAX));
        Downloader { store, client, opts, free_space }
    }

    pub fn with_free_space(mut self, f: impl Fn(&Path) -> u64 + Send + Sync + 'static) -> Downloader {
        self.free_space = Arc::new(f);
        self
    }

    pub async fn install(&self, id: &str, on_progress: ProgressFn, cancel: &CancellationToken) -> Result<PathBuf> {
        let (pack, _guards) = self.begin(id, cancel).await?;
        if matches!(self.store.status(id)?, PackStatus::Installed { .. }) {
            return self.store.pack_dir(id);
        }
        if pack.files.iter().any(FileSpec::offline_only) {
            return Err(Error::OfflineOnly);
        }
        let dl = self.store.downloads_dir(id, &pack.version);
        tokio::fs::create_dir_all(&dl).await?;

        let wanted = || pack.files.iter().enumerate().filter(|(_, f)| !f.skipped_online());
        let mut existing = 0;
        for (i, f) in wanted() {
            existing += if dl.join(format!("{i}.done")).is_file() { f.size } else { file_len(&dl.join(format!("{i}.part"))).min(f.size) };
        }
        let total: u64 = wanted().map(|(_, f)| f.size).sum();
        self.check_space(total - existing + pack.installed_size)?;

        let mut tr = Tracker { pack: id.into(), total, done: existing, session: 0, start: Instant::now(), last: Instant::now(), cb: on_progress };
        tr.emit(Phase::Downloading, true);
        let mut files = Vec::new();
        for (i, f) in pack.files.iter().enumerate() {
            files.push(if f.skipped_online() { Got::Skip } else { Got::Whole(self.fetch_file(i, f, &dl, &mut tr, cancel).await?) });
        }
        self.finish(&pack, files, &mut tr, cancel).await?;
        let _ = tokio::fs::remove_dir_all(&dl).await;
        self.store.pack_dir(id)
    }

    pub async fn install_from_file(&self, id: &str, paths: &[PathBuf], on_progress: ProgressFn, cancel: &CancellationToken) -> Result<PathBuf> {
        let (pack, _guards) = self.begin(id, cancel).await?;
        if matches!(self.store.status(id)?, PackStatus::Installed { .. }) {
            return self.store.pack_dir(id);
        }
        let mut tr = Tracker { pack: id.into(), total: paths.iter().map(|p| file_len(p)).sum(), done: 0, session: 0, start: Instant::now(), last: Instant::now(), cb: on_progress };
        tr.emit(Phase::Verifying, true);
        let mut whole: Vec<Option<PathBuf>> = vec![None; pack.files.len()];
        let mut members: Vec<Vec<Option<PathBuf>>> = pack.files.iter().map(|f| vec![None; f.unpacked.len()]).collect();
        for path in paths {
            let len = file_len(path);
            let actual = sha256_of(path).await?;
            let hit = |size: u64, sha: &str| size == len && sha.eq_ignore_ascii_case(&actual);
            if let Some(i) = (0..pack.files.len()).find(|&i| whole[i].is_none() && hit(pack.files[i].size, &pack.files[i].sha256)) {
                whole[i] = Some(path.clone());
            } else if let Some((i, j)) = pack.files.iter().enumerate().find_map(|(i, f)| f.unpacked.iter().enumerate().position(|(j, u)| members[i][j].is_none() && hit(u.size, &u.sha256)).map(|j| (i, j))) {
                members[i][j] = Some(path.clone());
            } else {
                return Err(Error::UnexpectedFile { file: path.display().to_string(), actual });
            }
            tr.done += len;
            tr.emit(Phase::Verifying, true);
        }
        let mut got = Vec::new();
        for ((f, w), m) in pack.files.iter().zip(whole).zip(members) {
            got.push(if let Some(p) = w {
                Got::Whole(p)
            } else if !m.is_empty() && m.iter().all(Option::is_some) {
                Got::Members(m.into_iter().flatten().collect())
            } else if m.iter().all(Option::is_none) {
                if !f.optional {
                    return Err(Error::Catalog(format!("缺文件：{}（{} 字节，sha256 {}）", f.url, f.size, f.sha256)));
                }
                Got::Skip
            } else {
                let lack: Vec<String> = f.unpacked.iter().zip(&m).filter(|(_, p)| p.is_none()).map(|(u, _)| format!("{}/{}（{} 字节，sha256 {}）", f.dest, u.path, u.size, u.sha256)).collect();
                return Err(Error::Catalog(format!("压缩包解出来的文件没给全，缺：{}", lack.join("、"))));
            });
        }
        self.check_space(pack.installed_size)?;
        self.finish(&pack, got, &mut tr, cancel).await?;
        let _ = tokio::fs::remove_dir_all(self.store.downloads_dir(id, &pack.version)).await;
        self.store.pack_dir(id)
    }

    async fn begin(&self, id: &str, cancel: &CancellationToken) -> Result<(Pack, (tokio::sync::OwnedMutexGuard<()>, std::fs::File))> {
        let pack = self.store.catalog().get(id)?.clone();
        if !pack.supports_current_os() {
            return Err(Error::Catalog(format!("{id} 不适用当前系统 {}", std::env::consts::OS)));
        }
        let lock = self.store.pack_lock(id);
        let guard = tokio::select! {
            g = lock.lock_owned() => g,
            _ = cancel.cancelled() => return Err(Error::Cancelled),
        };
        let file = self.lock_file(id, cancel).await?;
        Ok((pack, (guard, file)))
    }

    fn check_space(&self, need: u64) -> Result<()> {
        let free = (self.free_space)(self.store.root());
        if free < need {
            return Err(Error::InsufficientSpace { need, free });
        }
        Ok(())
    }

    async fn finish(&self, pack: &Pack, files: Vec<Got>, tr: &mut Tracker, cancel: &CancellationToken) -> Result<()> {
        tr.emit(Phase::Extracting, true);
        let tmp = self.store.tmp_dir(&pack.id, &pack.version);
        let _ = tokio::fs::remove_dir_all(&tmp).await;
        tokio::fs::create_dir_all(&tmp).await?;
        let (pk, tmp2, cancel2) = (pack.clone(), tmp.clone(), cancel.clone());
        let res = tokio::task::spawn_blocking(move || -> Result<()> {
            for (f, got) in pk.files.iter().zip(&files) {
                match got {
                    Got::Whole(path) => extract(path, f, &tmp2, &cancel2)?,
                    Got::Members(paths) => {
                        for (u, path) in f.unpacked.iter().zip(paths) {
                            place_member(path, f, u, &tmp2)?;
                        }
                    }
                    Got::Skip => {}
                }
            }
            let m = Marker { id: pk.id.clone(), version: pk.version.clone(), installed_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) };
            std::fs::write(tmp2.join(MARKER), serde_json::to_vec(&m).expect("marker json"))?;
            Ok(())
        })
        .await
        .map_err(|e| Error::Extract(e.to_string()))?;
        if let Err(e) = res {
            let _ = tokio::fs::remove_dir_all(&tmp).await;
            return Err(e);
        }
        self.commit(pack, &tmp)?;
        tr.done = tr.total;
        tr.emit(Phase::Done, true);
        Ok(())
    }

    async fn lock_file(&self, id: &str, cancel: &CancellationToken) -> Result<std::fs::File> {
        let f = self.store.open_lock_file(id)?;
        loop {
            match f.try_lock() {
                Ok(()) => return Ok(f),
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(100)) => {}
                _ = cancel.cancelled() => return Err(Error::Cancelled),
            }
        }
    }

    fn commit(&self, pack: &Pack, tmp: &Path) -> Result<()> {
        let root = self.store.pack_root_of(&pack.id);
        std::fs::create_dir_all(&root)?;
        let target = root.join(&pack.version);
        if target.exists() {
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::rename(tmp, &target)?;
        for e in std::fs::read_dir(&root)?.flatten() {
            if e.path() != target {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        Ok(())
    }

    async fn fetch_file(&self, i: usize, spec: &FileSpec, dir: &Path, tr: &mut Tracker, cancel: &CancellationToken) -> Result<PathBuf> {
        let done = dir.join(format!("{i}.done"));
        if done.is_file() {
            tr.emit(Phase::Verifying, true);
            if file_len(&done) == spec.size && verify(&done, &spec.sha256).await.is_ok() {
                return Ok(done);
            }
            tr.done = tr.done.saturating_sub(spec.size);
            tokio::fs::remove_file(&done).await?;
        }
        let part = dir.join(format!("{i}.part"));
        let mut last: Option<Error> = None;
        for url in self.store.catalog().urls_for(spec) {
            let mut fresh_retry = false;
            loop {
                let had_prefix = file_len(&part) > 0;
                match self.fetch_url(&url, spec, &part, tr, cancel).await {
                    Ok(()) => {}
                    Err(e @ Error::Http(_)) => {
                        last = Some(e);
                        break;
                    }
                    Err(e) => return Err(e),
                }
                tr.emit(Phase::Verifying, true);
                match verify(&part, &spec.sha256).await {
                    Ok(()) => {
                        tokio::fs::rename(&part, &done).await?;
                        return Ok(done);
                    }
                    Err(e @ Error::ChecksumMismatch { .. }) => {
                        tr.done = tr.done.saturating_sub(file_len(&part));
                        let _ = tokio::fs::remove_file(&part).await;
                        if had_prefix && !fresh_retry {
                            fresh_retry = true;
                            continue;
                        }
                        last = Some(e);
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Err(last.unwrap_or_else(|| http("没有可用地址")))
    }

    async fn fetch_url(&self, url: &str, spec: &FileSpec, part: &Path, tr: &mut Tracker, cancel: &CancellationToken) -> Result<()> {
        let mut attempt = 0;
        loop {
            match self.try_once(url, spec, part, tr, cancel).await {
                Ok(()) => return Ok(()),
                Err(Fail::Stop(e)) => return Err(e),
                Err(Fail::Retry(e)) if attempt >= self.opts.retries => return Err(e),
                Err(Fail::Retry(_)) => {
                    let wait = self.opts.backoff * 2u32.pow(attempt);
                    attempt += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = cancel.cancelled() => return Err(Error::Cancelled),
                    }
                }
            }
        }
    }

    async fn try_once(&self, url: &str, spec: &FileSpec, part: &Path, tr: &mut Tracker, cancel: &CancellationToken) -> std::result::Result<(), Fail> {
        let mut offset = file_len(part);
        if offset > spec.size {
            tr.done = tr.done.saturating_sub(offset);
            tokio::fs::remove_file(part).await.map_err(|e| Fail::Stop(e.into()))?;
            offset = 0;
        }
        if offset == spec.size {
            return Ok(());
        }
        let mut req = self.client.get(url);
        if offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
        }
        let resp = tokio::select! {
            r = req.send() => r.map_err(|e| Fail::Retry(http(e)))?,
            _ = cancel.cancelled() => return Err(Fail::Stop(Error::Cancelled)),
        };
        let status = resp.status().as_u16();
        match status {
            206 => {}
            200 => {
                if offset > 0 {
                    tr.done = tr.done.saturating_sub(offset);
                    offset = 0;
                }
            }
            416 => {
                tr.done = tr.done.saturating_sub(offset);
                let _ = tokio::fs::remove_file(part).await;
                return Err(Fail::Retry(http("416 断点位置无效，已清掉重下")));
            }
            408 | 429 | 500..=599 => return Err(Fail::Retry(http(format!("服务器返回 {status}")))),
            _ => return Err(Fail::Stop(http(format!("服务器返回 {status}")))),
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(offset > 0)
            .truncate(offset == 0)
            .open(part)
            .await
            .map_err(|e| Fail::Stop(e.into()))?;
        let mut stream = resp.bytes_stream();
        let mut written = 0u64;
        let res: std::result::Result<(), Fail> = loop {
            let next = tokio::select! {
                n = tokio::time::timeout(self.opts.stall_timeout, stream.next()) => n,
                _ = cancel.cancelled() => break Err(Fail::Stop(Error::Cancelled)),
            };
            match next {
                Err(_) => break Err(Fail::Retry(http("太久没收到数据"))),
                Ok(None) => break Ok(()),
                Ok(Some(Err(e))) => break Err(Fail::Retry(http(e))),
                Ok(Some(Ok(b))) => {
                    if let Err(e) = file.write_all(&b).await {
                        break Err(Fail::Stop(e.into()));
                    }
                    written += b.len() as u64;
                    tr.add(b.len() as u64);
                }
            }
        };
        let flushed = file.flush().await;
        res?;
        flushed.map_err(|e| Fail::Stop(e.into()))?;
        let len = offset + written;
        if len < spec.size {
            return Err(Fail::Retry(http("连接提前断开")));
        }
        if len > spec.size {
            tr.done = tr.done.saturating_sub(len);
            let _ = tokio::fs::remove_file(part).await;
            return Err(Fail::Stop(http("文件比目录里写的大")));
        }
        Ok(())
    }
}

fn file_len(p: &Path) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}

async fn sha256_of(path: &Path) -> Result<String> {
    let p = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        let mut f = std::fs::File::open(p)?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(hex::encode(h.finalize()))
    })
    .await
    .map_err(|e| Error::Extract(e.to_string()))?
    .map_err(Error::from)
}

async fn verify(path: &Path, expected: &str) -> Result<()> {
    let actual = sha256_of(path).await?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(Error::ChecksumMismatch { file: path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into()), expected: expected.into(), actual })
    }
}
