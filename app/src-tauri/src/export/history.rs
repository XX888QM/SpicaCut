use super::*;
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};

const HISTORY_LIMIT: usize = 200;
const RECORD_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Request {
    Video(Box<ExportOptions>),
    Audio {
        format: String,
        ranges: Option<Vec<(i64, i64)>>,
        loudness: Option<f64>,
        timeline: Option<String>,
        stem: Option<String>,
    },
    Gif { from: i64, to: i64, more: GifMore, timeline: Option<String> },
}

pub(super) fn label<'de, D: serde::Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    let value = String::deserialize(d)?;
    ["video", "audio", "gif", "running", "done", "failed", "cancelled"]
        .into_iter().find(|&v| v == value).ok_or_else(|| serde::de::Error::custom("任务类型或状态无效"))
}

impl ExportJob {
    pub(super) fn save(&mut self, dir: Option<&Path>) {
        let Some(dir) = dir else { return };
        self.persistence_error = None;
        let write = || -> Res<()> {
            fs::create_dir_all(dir)?;
            if !dir.symlink_metadata()?.is_dir() {
                return Err(CmdError::invalid("任务记录目录无效"));
            }
            let mut bytes = vec![0; RECORD_BYTES as usize];
            let mut remaining = bytes.as_mut_slice();
            serde_json::to_writer(&mut remaining, &(&*self, self.request.as_deref())).map_err(|e| {
                if e.io_error_kind() == Some(std::io::ErrorKind::WriteZero) {
                    CmdError::invalid("单项导出记录超过 128 KiB，未能保存")
                } else {
                    e.into()
                }
            })?;
            let len = RECORD_BYTES as usize - remaining.len();
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(&bytes[..len])?;
            file.as_file().sync_all()?;
            file.persist(dir.join(format!("{}.json", self.job))).map_err(|e| e.error)?;
            Ok(())
        };
        self.persistence_error = write().err().map(|e| e.message);
    }

    pub(super) fn finish(&mut self, dir: Option<&Path>) {
        self.queued = false;
        self.eta_sec = None;
        self.fps = None;
        if self.state == "done" {
            self.request = None;
        }
        self.retryable = self.request.is_some();
        self.save(dir);
    }
}

impl Exports {
    pub(super) fn record(&self, id: &str, kind: &'static str, output: String, request: Option<Request>) -> ExportJob {
        ExportJob {
            job: format!("e{}", self.next.fetch_add(1, Ordering::Relaxed)),
            id: id.into(), output, kind, state: "running", progress: 0.0, fps: None, eta_sec: None,
            error: None, warnings: vec![], queued: false, files: vec![], created_at: crate::dirs::now_ms(),
            retryable: false, interrupted: false, restored: false, persistence_error: None, request: request.map(Arc::new),
        }
    }

    pub fn with_history(mut self, dir: PathBuf) -> Self {
        self.history = Some(dir.clone());
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) { return self; }
        let Ok(entries) = fs::read_dir(&dir) else { return self };
        let mut newest = BTreeSet::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|s| s != "json") { continue; }
            let Some(key) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let Some(n) = key.strip_prefix('e').and_then(|s| s.parse::<u64>().ok()).filter(|&n| n < u64::MAX / 2) else { continue };
            self.next.fetch_max(n + 1, Ordering::Relaxed);
            if !entry.file_type().is_ok_and(|t| t.is_file()) { continue; }
            if key != format!("e{n}") { continue; }
            newest.insert(n);
            if newest.len() > HISTORY_LIMIT { newest.pop_first(); }
        }
        let mut all = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        for n in newest {
            let key = format!("e{n}");
            let path = dir.join(format!("{key}.json"));
            if !path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= RECORD_BYTES) { continue; }
            let Ok(file) = fs::File::open(&path) else { continue };
            let mut data = Vec::new();
            if file.take(RECORD_BYTES + 1).read_to_end(&mut data).is_err() || data.len() as u64 > RECORD_BYTES { continue; }
            let Ok((mut j, request)) = serde_json::from_slice::<(ExportJob, Option<Request>)>(&data) else { continue };
            if j.job != key || !matches!(j.state, "running" | "done" | "failed" | "cancelled") ||
                !matches!(j.kind, "video" | "audio" | "gif") { continue; }
            j.restored = true;
            j.persistence_error = None;
            if j.state == "running" {
                j.interrupted = true;
                j.state = "failed";
                j.error = Some("上次导出中断".into());
                j.files.clear();
            }
            j.queued = false;
            j.request = request.filter(|_| j.state != "done").map(Arc::new);
            j.retryable = j.request.is_some();
            all.insert(j.job.clone(), (j, Reporter::silent()));
        }
        drop(all);
        self
    }
}

impl crate::App {
    pub fn submit_export(&self, id: &str, mut options: ExportOptions) -> Res<ExportJob> {
        self.video_job(id, &mut options, false).inspect_err(|err| {
            let mut all = self.exports.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let mut j = self.exports.record(id, "video", options.output.clone().unwrap_or_default(), Some(Request::Video(Box::new(options))));
            j.state = "failed";
            j.error = Some(err.message.clone());
            j.finish(self.exports.history.as_deref());
            all.insert(j.job.clone(), (j.clone(), Reporter::silent()));
            notify(&self.exports.jobs, &self.exports.emit, all, j, true);
        })
    }

    pub fn retry_export(&self, job: &str, folder: Option<&str>) -> Res<ExportJob> {
        let (id, output, request) = {
            let mut all = self.exports.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let (j, _) = all.get_mut(job).ok_or_else(|| CmdError::not_found("没有这个导出任务"))?;
            if !j.retryable || !matches!(j.state, "failed" | "cancelled") {
                return Err(CmdError::invalid("这个任务不能重试或已经重新排队"));
            }
            let path = Path::new(&j.output);
            let output = if j.output.is_empty() {
                None
            } else if let Some(folder) = folder {
                let dir = Path::new(folder);
                if !dir.is_absolute() || !dir.is_dir() { return Err(CmdError::invalid("请选择现有的导出文件夹")); }
                let name = path.file_name().ok_or_else(|| CmdError::invalid("导出文件名无效"))?;
                Some(dir.join(name).display().to_string())
            } else {
                if j.restored && (path.parent() != Some(self.export_dir().as_path()) || path.components().any(|x| x == std::path::Component::ParentDir)) {
                    return Err(CmdError::new("choose_folder", "请重新确认导出文件夹"));
                }
                Some(j.output.clone())
            };
            let request = j.request.as_deref().cloned().ok_or_else(|| CmdError::invalid("没有保存重试参数"))?;
            j.retryable = false;
            (j.id.clone(), output, request)
        };
        let result = match request {
            Request::Video(mut opts) => {
                opts.output = output;
                self.video_job(&id, &mut opts, true)
            }
            Request::Audio { format, ranges, loudness, timeline, stem } => {
                self.audio_job(&id, &format, output.as_deref(), ranges, loudness, timeline, stem, true)
            }
            Request::Gif { from, to, more, timeline } => {
                self.gif_job(&id, from, to, output.as_deref(), more, timeline, true)
            }
        };
        update(&self.exports.jobs, &self.exports.emit, job, |j| {
            if result.is_ok() {
                j.request = None;
            } else {
                j.retryable = true;
                if let Err(e) = &result { j.error = Some(e.message.clone()); }
            }
            j.save(self.exports.history.as_deref());
        });
        result
    }
}
