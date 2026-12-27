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

#[cfg(test)]
mod tests {
    use super::*;

    struct Check;
    impl Exporter for Check {
        fn ready(&self) -> bool { true }
        fn run(&self, _: &Project, _: &Path, o: &ExportOptions, out: &Path, _: &Reporter) -> Res<Vec<String>> {
            assert_eq!(o.fps, Some(25.0));
            assert_eq!(o.quality, Some(Quality::High));
            assert_eq!(o.range, Some((0, 1_000_000)));
            assert_eq!(o.sidecar_path.as_deref(), Some(out.with_extension("srt").as_path()));
            write_new(out, b"new")?;
            Ok(vec![])
        }
    }

    fn queue(dir: &Path) -> Exports {
        Exports::new(Arc::new(Check), Arc::new(|_, _| {})).with_history(dir.to_owned())
    }

    #[test]
    fn rejected_exports_share_the_notification_queue_even_during_callbacks() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path();
        let dirs = crate::dirs::Dirs::new(base.join("data"), base.join("cache"), &base.join("movies"));
        let owner = Arc::new(std::sync::OnceLock::<std::sync::Weak<crate::App>>::new());
        let handle = owner.clone();
        let (send, events) = std::sync::mpsc::channel();
        let app = Arc::new(crate::App::new(dirs, base.join("exe"), false, None, Arc::new(move |name, v| {
            if !name.starts_with("export:") { return; }
            let app = handle.get().unwrap().upgrade().unwrap();
            assert!(app.exports.jobs.try_lock().is_ok());
            assert_eq!(v["state"], "failed");
            if name == "export:progress" && v["output"] == "first.exe" {
                let opts = ExportOptions { output: Some("second.exe".into()), ..Default::default() };
                app.submit_export(v["id"].as_str().unwrap(), opts).unwrap_err();
            }
            send.send((v["output"].as_str().unwrap().to_owned(), name.to_owned())).unwrap();
        })).unwrap());
        assert!(owner.set(Arc::downgrade(&app)).is_ok());
        let draft = app.store.create(Some("demo"), crate::new_project).unwrap();
        let opts = ExportOptions { output: Some("first.exe".into()), ..Default::default() };
        app.submit_export(&draft.id, opts).unwrap_err();
        for file in ["first.exe", "second.exe"] {
            for name in ["export:progress", "export:finished"] {
                assert_eq!(events.recv_timeout(std::time::Duration::from_secs(3)).unwrap(), (file.into(), name.into()));
            }
        }
        assert!(events.try_recv().is_err());
        assert_eq!(app.exports.jobs().len(), 2);
    }

    #[test]
    fn restart_retry_preserves_settings_validates_location_and_never_overwrites() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path();
        let history = base.join("queue");
        let dirs = crate::dirs::Dirs::new(base.join("data"), base.join("cache"), &base.join("movies"));
        let mut app = crate::App::new(dirs, base.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let draft = app.store.create(Some("demo"), crate::new_project).unwrap();
        let file = base.join("demo.mp4");
        let opts = ExportOptions { fps: Some(25.0), quality: Some(Quality::High), range: Some((0, 1_000_000)), sidecar: Some(SubFormat::Srt), ..Default::default() };
        let mut j = queue(&history).record(&draft.id, "video", file.display().to_string(), Some(Request::Video(Box::new(opts))));
        j.queued = true;
        j.save(Some(&history));
        assert!(j.persistence_error.is_none());
        fs::write(&file, b"old").unwrap();
        fs::write(history.join("e9.json"), b"broken").unwrap();
        app.exports = queue(&history);
        let old = app.exports.jobs().pop().unwrap();
        assert!(old.interrupted && !old.queued && old.retryable && old.restored);
        assert_eq!(app.retry_export(&j.job, None).unwrap_err().code, "choose_folder");
        let next = app.retry_export(&j.job, base.to_str()).unwrap();
        assert_eq!(next.job, "e10");
        assert!(next.output.ends_with("demo (2).mp4"));
        assert!(app.retry_export(&j.job, base.to_str()).is_err());
        assert_eq!(app.exports.wait(&next.job).unwrap().state, "done");
        assert_eq!(fs::read(&file).unwrap(), b"old");
        assert_eq!(fs::read(&next.output).unwrap(), b"new");
        let all = queue(&history).jobs();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|j| j.restored && !j.retryable));
        let mut invalid = ExportOptions::default();
        invalid.output = Some(base.join("bad.exe").display().to_string());
        let err = app.submit_export(&draft.id, invalid).unwrap_err();
        let rejected = queue(&history).jobs().pop().unwrap();
        assert_eq!(rejected.error, Some(err.message));
        assert!(rejected.retryable && app.retry_export(&rejected.job, base.to_str()).is_err());
        assert!(!base.join("bad.exe").exists());
    }

    #[test]
    fn bounded_history_keeps_disk_records_and_reserves_skipped_ids() {
        let dir = tempfile::tempdir().unwrap();
        let ex = queue(dir.path());
        for _ in 0..=HISTORY_LIMIT {
            let mut j = ex.record("d", "video", "demo.mp4".into(), None);
            j.state = "done";
            fs::write(dir.path().join(format!("{}.json", j.job)), serde_json::to_vec(&(j, None::<Request>)).unwrap()).unwrap();
        }
        let mut over = ex.record("d", "video", "big.mp4".into(), None);
        over.error = Some("x".repeat(RECORD_BYTES as usize));
        let large = dir.path().join(format!("{}.json", over.job));
        fs::write(&large, serde_json::to_vec(&(over, None::<Request>)).unwrap()).unwrap();
        let len = fs::metadata(&large).unwrap().len();
        assert!(len > RECORD_BYTES);
        let restored = queue(dir.path());
        let jobs = restored.jobs();
        assert_eq!(jobs.len(), HISTORY_LIMIT - 1);
        assert_eq!(jobs.first().unwrap().job, "e3");
        assert_eq!(jobs.last().unwrap().job, format!("e{}", HISTORY_LIMIT + 1));
        assert_eq!(restored.record("d", "video", String::new(), None).job, format!("e{}", HISTORY_LIMIT + 3));
        assert!(dir.path().join("e1.json").is_file());
        assert_eq!(fs::metadata(large).unwrap().len(), len);
    }

    #[test]
    fn oversized_update_reports_failure_and_keeps_last_saved_record() {
        let dir = tempfile::tempdir().unwrap();
        let ex = queue(dir.path());
        let mut j = ex.record("d", "video", "demo.mp4".into(), None);
        j.state = "failed";
        j.error = Some("original".into());
        j.save(Some(dir.path()));
        assert!(j.persistence_error.is_none());
        j.error = Some("x".repeat(RECORD_BYTES as usize));
        j.save(Some(dir.path()));
        assert!(j.persistence_error.as_deref().unwrap().contains("128 KiB"));
        assert_eq!(queue(dir.path()).jobs()[0].error.as_deref(), Some("original"));
        j.error = Some("short".into());
        j.save(Some(dir.path()));
        assert!(j.persistence_error.is_none());
        assert_eq!(queue(dir.path()).jobs()[0].error.as_deref(), Some("short"));
    }

    #[test]
    fn retry_requires_original_timeline_for_video_audio_stems_and_gif() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path();
        let dirs = crate::dirs::Dirs::new(base.join("data"), base.join("cache"), &base.join("movies"));
        let mut app = crate::App::new(dirs, base.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        app.exports = queue(&base.join("queue"));
        let draft = app.store.create(Some("demo"), crate::new_project).unwrap();
        let id = &draft.id;
        let mut doc = app.store.read(id).unwrap();
        doc["tracks"][0]["clips"] = serde_json::json!([{
            "id": "c1", "start": 0, "src_in": 0, "src_out": 2_000_000, "source": {"type": "video", "path": "source.mp4"}
        }]);
        app.store.write(id, &doc).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let first = app.exports.spawn("block", "video", base.join("block.mp4"), move |_, _| {
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
            Ok(vec![])
        });
        let enqueue = || {
            let start = app.exports.jobs().len();
            app.submit_export(id, ExportOptions::default()).unwrap();
            app.export_audio_more(id, "wav", None, None, None, None).unwrap();
            app.export_audio_stems(id, "wav", None, None, None, None, None).unwrap();
            app.export_gif_more(id, 0, 1_000_000, None, GifMore::default(), None).unwrap();
            let jobs = app.exports.jobs().split_off(start);
            assert_eq!(jobs.len(), 4);
            for j in &jobs { app.exports.cancel(&j.job).unwrap(); }
            jobs
        };
        let unbound = enqueue();
        let mut project = app.sessions.project(id).unwrap();
        let other = project.push_timeline("other", Project::new(1080, 1920, yunxin_core::Fps::new(30, 1))).unwrap();
        let original = project.timelines[project.active_timeline().unwrap()].id.0.clone();
        app.sessions.close(id);
        app.store.write(id, &serde_json::to_value(project).unwrap()).unwrap();
        for j in unbound {
            assert!(app.retry_export(&j.job, None).unwrap_err().message.contains("重新选择时间线"));
        }
        let bound = enqueue();
        let invalid = ExportOptions { fps: Some(0.0), ..Default::default() };
        app.submit_export(id, invalid).unwrap_err();
        let rejected = app.exports.jobs().pop().unwrap();
        let check = |j: &ExportJob| {
            let timeline = match j.request.as_deref().unwrap() {
                Request::Video(o) => &o.timeline,
                Request::Audio { timeline, .. } | Request::Gif { timeline, .. } => timeline,
            };
            assert_eq!(timeline.as_ref(), Some(&original));
        };
        check(&rejected);
        app.sessions.apply(id, &[yunxin_core::Op::SwitchTimeline { timeline: other }], crate::editor::By::Ui).unwrap();
        for j in bound {
            check(&j);
            let retry = app.retry_export(&j.job, None).unwrap();
            check(&retry);
            app.exports.cancel(&retry.job).unwrap();
        }
        tx.send(()).unwrap();
        assert_eq!(app.exports.wait(&first.job).unwrap().state, "done");
    }

    #[test]
    fn cancel_queued_and_storage_failure_are_visible() {
        let t = tempfile::tempdir().unwrap();
        let history = t.path().join("jobs");
        let ex = queue(&history);
        let (tx, rx) = std::sync::mpsc::channel();
        let first = ex.spawn("d", "video", t.path().join("first.mp4"), move |_, _| {
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            Ok(vec![])
        });
        let second = ex.start("d", Project::new(1080, 1920, yunxin_core::Fps::new(30, 1)), t.path().into(), ExportOptions::default(), t.path().join("next.mp4"));
        ex.cancel(&second.job).unwrap();
        let saved = queue(&history).jobs().pop().unwrap();
        assert_eq!(saved.state, "cancelled");
        assert!(saved.retryable && !saved.interrupted);
        tx.send(()).unwrap();
        assert_eq!(ex.wait(&first.job).unwrap().state, "done");
        let file = t.path().join("blocked");
        fs::write(&file, b"original").unwrap();
        let ex = queue(&file);
        let failed = ex.spawn("d", "video", t.path().join("bad.mp4"), |_, _| Err(CmdError::invalid("actual reason")));
        let end = ex.wait(&failed.job).unwrap();
        assert!(end.persistence_error.is_some());
        assert_eq!(end.error.as_deref(), Some("actual reason"));
        assert_eq!(fs::read(file).unwrap(), b"original");
    }
}
