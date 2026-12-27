
use crate::error::{CmdError, Res};
use crate::Emit;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use yunxin_models::{CancellationToken, Catalog, Downloader, PackStatus, Phase, Progress, Store};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProgress {
    pub id: String,
    pub phase: &'static str,
    pub downloaded: u64,
    pub total: u64,
    pub speed_bps: u64,
    pub eta_sec: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub features: Vec<String>,
    pub license: String,
    pub download_size: u64,
    pub size_on_disk: u64,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<ModelProgress>,
    pub no_url: bool,
    pub files: Vec<PackFile>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackFile {
    pub name: String,
    pub size: u64,
    pub optional: bool,
    pub no_url: bool,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_en: Option<String>,
}

fn file_name(f: &yunxin_models::FileSpec) -> String {
    let from_url = f.url.rsplit('/').next().unwrap_or_default();
    if from_url.is_empty() && f.dest.is_empty() && f.archive == yunxin_models::Archive::TarBz2 {
        return "本地听写模型.tar.bz2".into();
    }
    if (f.archive == yunxin_models::Archive::Plain && !f.dest.is_empty()) || from_url.is_empty() {
        f.dest.clone()
    } else {
        from_url.to_string()
    }
}

fn font_title(file: &str) -> Option<(String, String)> {
    let lower = file.to_ascii_lowercase();
    if !(lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")) {
        return None;
    }
    yunxin_render_text::fonts::CHINESE_NAMES
        .iter()
        .filter(|(en, _)| lower.starts_with(&en.replace(' ', "").to_ascii_lowercase()))
        .max_by_key(|(en, _)| en.len())
        .map(|(en, zh)| (zh.to_string(), en.to_string()))
}

fn no_url(f: &yunxin_models::FileSpec) -> bool {
    f.offline_only() || f.skipped_online()
}

fn sha256_file(p: &std::path::Path) -> std::io::Result<String> {
    use sha2::Digest as _;
    use std::io::Read as _;
    let mut f = std::fs::File::open(p)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

fn base(p: &std::path::Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

pub struct Models {
    store: Arc<Store>,
    downloader: Arc<Downloader>,
    jobs: Arc<Mutex<HashMap<String, (CancellationToken, ModelProgress)>>>,
    emit: Emit,
    installed: Arc<Mutex<Option<Hook>>>,
}

pub type Hook = Box<dyn Fn() + Send + Sync>;

pub fn speech_dir(store: &Store, dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let packs = store.root().join("packs");
    let version = |id: &str| {
        store
            .catalog()
            .get(id)
            .map(|p| p.version.clone())
            .unwrap_or_default()
    };
    let model = store.catalog().packs_for_feature("asr").into_iter()
        .find(|p| p.files.iter().any(|f| f.offline_only()))
        .map_or("asr-local", |p| &p.id);
    let links = [
        ("程序", packs.join("asr-runtime-macos")),
        ("识别模型", packs.join(model)),
        ("对时间模型", packs.join("asr-aligner-zh")),
        (
            "有没有人说话",
            packs.join("asr-vad").join(version("asr-vad")),
        ),
    ];
    std::fs::create_dir_all(dir)?;
    for (name, to) in links {
        let link = dir.join(name);
        if std::fs::read_link(&link).ok().as_deref() != Some(to.as_path()) {
            if link.is_symlink() {
                std::fs::remove_file(&link)?;
            } else if link.exists() {
                continue;
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&to, &link)?;
            #[cfg(not(unix))]
            let _ = &to;
        }
    }
    Ok(dir.to_path_buf())
}

pub fn font_dir(store: &Store) -> std::path::PathBuf {
    store.root().join("packs/fonts-cn-1")
}

pub fn engine_config(
    store: &Store,
    data: &std::path::Path,
    exe_dir: &std::path::Path,
    library: &std::path::Path,
    settings: &crate::settings::Settings,
) -> yunxin_engine::Config {
    #[allow(clippy::needless_update)]
    yunxin_engine::Config {
        speech_dir: speech_dir(store, &data.join("语音识别")).ok(),
        library_dir: Some(library.to_path_buf()),
        words_file: Some(data.join("words.json")),
        ffmpeg_dir: Some(exe_dir.to_path_buf()).filter(|d| d.join("ffmpeg").is_file()),
        face_model: store
            .path_of("face-yunet", "face_detection_yunet_2023mar.onnx")
            .ok(),
        face_mesh_model: store.path_of("face-mesh-478", "face_mesh_478.onnx").ok(),
        separation_dir: store.pack_dir("vocal-split-spleeter").ok(),
        matting_model: store.path_of("matting-modnet", "portrait.onnx").ok(),
        font_dirs: vec![font_dir(store)],
        hot_words: settings
            .shop
            .name
            .iter()
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect(),
        proxies: settings.preview.proxy_on,
        proxy_size: Some(settings.preview.proxy_size),
        customer: true,
        ..Default::default()
    }
}

fn add_optional(store: &Store, pack: &yunxin_models::Pack, paths: &[std::path::PathBuf]) -> Res<()> {
    let dir = store.pack_dir(&pack.id)?;
    let mut plan = Vec::new();
    for path in paths {
        let len = std::fs::metadata(path)?.len();
        let sha = sha256_file(path)?;
        let f = pack.files.iter().find(|f| f.size == len && f.sha256.eq_ignore_ascii_case(&sha));
        match f {
            Some(f) if f.archive == yunxin_models::Archive::Plain && !f.dest.is_empty() => {
                if !dir.join(&f.dest).is_file() {
                    plan.push((path.clone(), dir.join(&f.dest)));
                }
            }
            Some(_) => return Err(CmdError::invalid(format!("「{}」这个包已经装好了，「{}」不用再装", pack.name, base(path)))),
            None => {
                let other = store.catalog().packs.iter().find(|o| {
                    o.id != pack.id && o.files.iter().any(|f| f.size == len && f.sha256.eq_ignore_ascii_case(&sha))
                });
                return Err(CmdError::invalid(match other {
                    Some(o) => format!("「{}」是「{}」的文件，不是「{}」的：到「{}」那一行装", base(path), o.name, pack.name, o.name),
                    None => format!("「{}」不是「{}」要的文件（大小或内容对不上），换一个", base(path), pack.name),
                }));
            }
        }
    }
    if plan.is_empty() {
        return Err(CmdError::invalid(format!("「{}」已经装好了，这些文件都有了", pack.name)));
    }
    for (from, to) in plan {
        let tmp = to.with_extension("yx-adding");
        std::fs::copy(&from, &tmp)?;
        std::fs::rename(&tmp, &to)?;
    }
    Ok(())
}

fn phase(p: Phase) -> &'static str {
    match p {
        Phase::Downloading => "downloading",
        Phase::Verifying => "verifying",
        Phase::Extracting => "extracting",
        Phase::Done => "done",
    }
}

impl Models {
    pub fn new(root: std::path::PathBuf, emit: Emit) -> Res<Models> {
        let mut catalog = Catalog::builtin();
        let packs = root.join("packs");
        let version = &catalog.get("asr-local")?.version;
        if !packs.join("asr-local").exists() {
            let mut legacy = std::fs::read_dir(&packs).into_iter().flatten().flatten().filter_map(|e| {
                let id = e.file_name().into_string().ok()?;
                if !id.starts_with("asr-") || catalog.get(&id).is_ok() || !e.file_type().ok()?.is_dir() {
                    return None;
                }
                let dir = e.path().join(version);
                let marker: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(".installed.json")).ok()?).ok()?;
                (marker["id"] == id && marker["version"] == version.as_str()
                    && ["conv_frontend.onnx", "encoder.int8.onnx", "decoder.int8.onnx", "tokenizer/vocab.json"].iter().all(|name| dir.join(name).is_file()))
                    .then_some(id)
            });
            if let (Some(id), None) = (legacy.next(), legacy.next()) {
                if let Some(p) = catalog.packs.iter_mut().find(|p| p.id == "asr-local") {
                    p.id = id;
                }
            }
        }
        let store = Arc::new(Store::open(root, catalog)?);
        Ok(Models {
            downloader: Arc::new(Downloader::new(store.clone())),
            store,
            jobs: Arc::default(),
            emit,
            installed: Arc::default(),
        })
    }

    pub fn on_installed(&self, hook: Hook) {
        *self.installed.lock().unwrap_or_else(|e| e.into_inner()) = Some(hook);
    }

    fn tell(hook: &Mutex<Option<Hook>>) {
        if let Some(h) = &*hook.lock().unwrap_or_else(|e| e.into_inner()) {
            h();
        }
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.store
    }

    pub fn list(&self) -> Vec<ModelPack> {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        self.store
            .list()
            .into_iter()
            .filter_map(|i| {
                let p = self.store.catalog().get(&i.id).ok()?;
                let (status, version, latest) = match i.status {
                    PackStatus::Missing => ("missing", None, None),
                    PackStatus::Installed { version } => ("installed", Some(version), None),
                    PackStatus::Outdated { installed, latest } => {
                        ("outdated", Some(installed), Some(latest))
                    }
                };
                Some(ModelPack {
                    description: p.description.clone(),
                    kind: p.kind.clone(),
                    features: p.features.clone(),
                    license: p.license.spdx.clone(),
                    download_size: i.download_size,
                    size_on_disk: i.size_on_disk,
                    status,
                    version,
                    latest,
                    job: jobs.get(&i.id).map(|j| j.1.clone()),
                    no_url: p.files.iter().any(|f| !f.optional && no_url(f)),
                    files: self.files_of(p, status != "missing"),
                    id: i.id,
                    name: i.name,
                })
            })
            .collect()
    }

    pub fn missing(&self, feature: &str) -> Vec<String> {
        self.store.missing_for_feature(feature)
    }

    fn files_of(&self, p: &yunxin_models::Pack, have: bool) -> Vec<PackFile> {
        let dir = self.store.pack_dir(&p.id).ok().filter(|_| have);
        p.files
            .iter()
            .map(|f| {
                let name = file_name(f);
                let title = font_title(&name);
                PackFile {
                    installed: dir.as_ref().is_some_and(|d| {
                        f.archive != yunxin_models::Archive::Plain || d.join(&f.dest).is_file()
                    }),
                    size: f.size,
                    optional: f.optional,
                    no_url: no_url(f),
                    title: title.as_ref().map(|t| t.0.clone()),
                    title_en: title.map(|t| t.1),
                    name,
                }
            })
            .collect()
    }

    pub fn download(&self, id: &str) -> Res<()> {
        let pack = self.store.catalog().get(id)?;
        if pack.files.iter().any(|f| !f.optional && no_url(f)) {
            return Err(CmdError::new(
                "invalid",
                format!("「{}」还没有下载地址，先用「从文件装」", pack.name),
            ));
        }
        let token = CancellationToken::new();
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if jobs.contains_key(id) {
                return Ok(());
            }
            let start = ModelProgress {
                id: id.into(),
                phase: "downloading",
                downloaded: 0,
                total: 0,
                speed_bps: 0,
                eta_sec: None,
                error: None,
            };
            jobs.insert(id.into(), (token.clone(), start));
        }
        let installed = self.installed.clone();
        let (jobs, emit, dl, id) = (
            self.jobs.clone(),
            self.emit.clone(),
            self.downloader.clone(),
            id.to_string(),
        );
        tauri::async_runtime::spawn(async move {
            let (jobs2, emit2) = (jobs.clone(), emit.clone());
            let on: yunxin_models::ProgressFn = Arc::new(move |p: &Progress| {
                let mp = ModelProgress {
                    id: p.pack.clone(),
                    phase: phase(p.phase),
                    downloaded: p.downloaded,
                    total: p.total,
                    speed_bps: p.speed_bps,
                    eta_sec: p.eta_secs,
                    error: None,
                };
                if let Some(j) = jobs2
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_mut(&p.pack)
                {
                    j.1 = mp.clone();
                }
                emit2(
                    "model:progress",
                    serde_json::to_value(&mp).unwrap_or_default(),
                );
            });
            let res = dl.install(&id, on, &token).await;
            let last = jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id)
                .map(|j| j.1);
            let mut end = last.unwrap_or(ModelProgress {
                id: id.clone(),
                phase: "done",
                downloaded: 0,
                total: 0,
                speed_bps: 0,
                eta_sec: None,
                error: None,
            });
            match res {
                Ok(_) => {
                    end.phase = "done";
                    Self::tell(&installed);
                }
                Err(yunxin_models::Error::Cancelled) => end.phase = "cancelled",
                Err(e) => {
                    end.phase = "failed";
                    end.error = Some(e.to_string());
                }
            }
            emit(
                "model:progress",
                serde_json::to_value(&end).unwrap_or_default(),
            );
        });
        Ok(())
    }

    pub async fn install_files(&self, id: &str, paths: Vec<std::path::PathBuf>) -> Res<()> {
        let pack = self.store.catalog().get(id)?.clone();
        if paths.is_empty() {
            return Err(CmdError::invalid("没选文件"));
        }
        if let Some(p) = paths.iter().find(|p| !p.is_file()) {
            return Err(CmdError::invalid(format!("「{}」不是文件", base(p))));
        }
        let token = CancellationToken::new();
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            if jobs.contains_key(id) {
                return Err(CmdError::busy(format!("「{}」正在下载或安装，等它做完", pack.name)));
            }
            let start = ModelProgress { id: id.into(), phase: "verifying", downloaded: 0, total: 0, speed_bps: 0, eta_sec: None, error: None };
            jobs.insert(id.into(), (token.clone(), start));
        }
        let (jobs, emit) = (self.jobs.clone(), self.emit.clone());
        let on: yunxin_models::ProgressFn = Arc::new(move |p: &Progress| {
            let mp = ModelProgress { id: p.pack.clone(), phase: phase(p.phase), downloaded: p.downloaded, total: p.total, speed_bps: 0, eta_sec: None, error: None };
            if let Some(j) = jobs.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&p.pack) {
                j.1 = mp.clone();
            }
            emit("model:progress", serde_json::to_value(&mp).unwrap_or_default());
        });
        let installed = matches!(self.store.status(id), Ok(PackStatus::Installed { .. }));
        let res = if installed {
            let (store, pk, ps) = (self.store.clone(), pack.clone(), paths.clone());
            tauri::async_runtime::spawn_blocking(move || add_optional(&store, &pk, &ps))
                .await
                .unwrap_or_else(|e| Err(CmdError::new("io", format!("后台出错：{e}"))))
        } else {
            match self.downloader.install_from_file(id, &paths, on, &token).await {
                Ok(_) => Ok(()),
                Err(yunxin_models::Error::Cancelled) => Err(CmdError::new("cancelled", "停了")),
                Err(e) => Err(self.why(&pack, &paths).unwrap_or_else(|| e.into())),
            }
        };
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        let end = |phase: &'static str, error: Option<String>| ModelProgress { id: id.into(), phase, downloaded: 0, total: 0, speed_bps: 0, eta_sec: None, error };
        let last = match &res {
            Ok(()) => end("done", None),
            Err(e) if e.code == "cancelled" => end("cancelled", None),
            Err(_) => end("cancelled", None),
        };
        (self.emit)("model:progress", serde_json::to_value(&last).unwrap_or_default());
        if res.is_ok() {
            Self::tell(&self.installed);
        }
        res
    }

    fn why(&self, pack: &yunxin_models::Pack, paths: &[std::path::PathBuf]) -> Option<CmdError> {
        let cat = self.store.catalog();
        let hit = |p: &yunxin_models::Pack, len: u64, sha: &str| {
            p.files.iter().position(|f| f.size == len && f.sha256.eq_ignore_ascii_case(sha))
                .map(Some)
                .or_else(|| p.files.iter().any(|f| f.unpacked.iter().any(|u| u.size == len && u.sha256.eq_ignore_ascii_case(sha))).then_some(None))
        };
        let mut mine = Vec::new();
        for path in paths {
            let len = std::fs::metadata(path).map_or(0, |m| m.len());
            let sha = sha256_file(path).ok()?;
            match hit(pack, len, &sha) {
                Some(i) => mine.push(i),
                None => {
                    let other = cat.packs.iter().find(|o| o.id != pack.id && hit(o, len, &sha).is_some());
                    return Some(CmdError::invalid(match other {
                        Some(o) => format!("「{}」是「{}」的文件，不是「{}」的：到「{}」那一行装", base(path), o.name, pack.name, o.name),
                        None => format!("「{}」不是「{}」要的文件（大小或内容对不上），换一个", base(path), pack.name),
                    }));
                }
            }
        }
        let lack: Vec<String> = pack
            .files
            .iter()
            .enumerate()
            .filter(|(i, f)| !f.optional && !mine.contains(&Some(*i)) && f.unpacked.is_empty())
            .map(|(_, f)| file_name(f))
            .collect();
        if lack.is_empty() {
            return None;
        }
        Some(CmdError::invalid(if pack.files.iter().any(|f| !f.optional && no_url(f)) {
            format!("还缺：{}。一起选上再装", lack.join("、"))
        } else {
            format!("这只是「{}」的一部分，还缺：{}。先点「下载」装上这个包，再用「从文件装」加上它们", pack.name, lack.join("、"))
        }))
    }

    pub fn locate(&self, id: &str) -> Res<Vec<String>> {
        let pack = self.store.catalog().get(id)?;
        let have = !matches!(self.store.status(id), Ok(PackStatus::Missing));
        let mut out = Vec::new();
        for f in self.files_of(pack, have).into_iter().filter(|f| f.no_url && !f.installed) {
            let Ok(o) = std::process::Command::new("/usr/bin/mdfind").args(["-name", &f.name]).output() else { break };
            let found = String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(std::path::PathBuf::from)
                .find(|p| base(p) == f.name && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == f.size));
            out.extend(found.map(|p| p.display().to_string()));
        }
        Ok(out)
    }

    pub fn cancel(&self, id: &str) {
        if let Some(j) = self.jobs.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            j.0.cancel();
        }
    }

    pub fn remove(&self, id: &str) -> Res<()> {
        if self
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(id)
        {
            return Err(CmdError::busy("正在下载，先停下再删"));
        }
        self.store.remove(id)?;
        Self::tell(&self.installed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_builtin_catalog_as_missing() {
        let t = tempfile::tempdir().unwrap();
        let m = Models::new(t.path().join("models"), Arc::new(|_: &str, _| {})).unwrap();
        let l = m.list();
        assert!(!l.is_empty());
        assert!(l.iter().all(|p| p.status == "missing" && p.job.is_none()));
        assert!(!m.missing("asr").is_empty());
        assert_eq!(m.download("没有这个").unwrap_err().code, "not_found");
    }

    #[cfg(unix)]
    #[test]
    fn speech_uses_only_complete_installs_and_preserves_existing_files() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("models");
        let dir = root.join("packs/asr-legacy/2026-03-25");
        std::fs::create_dir_all(dir.join("tokenizer")).unwrap();
        for name in ["conv_frontend.onnx", "encoder.int8.onnx", "decoder.int8.onnx", "tokenizer/vocab.json"] {
            std::fs::write(dir.join(name), b"test").unwrap();
        }
        let open = || Models::new(root.clone(), Arc::new(|_, _| {})).unwrap();
        assert!(open().missing("asr").contains(&"asr-local".to_string()));
        std::fs::write(dir.join(".installed.json"), br#"{"id":"asr-legacy","version":"2026-03-25"}"#).unwrap();
        let m = open();
        let pack = m.list().into_iter().find(|p| p.id == "asr-legacy").unwrap();
        assert!(pack.no_url && pack.status == "installed");
        assert!(m.download(&pack.id).is_err());
        let speech = t.path().join("speech");
        std::fs::create_dir(&speech).unwrap();
        std::fs::write(speech.join("程序"), b"keep").unwrap();
        speech_dir(m.store(), &speech).unwrap();
        assert_eq!(std::fs::read(speech.join("程序")).unwrap(), b"keep");
        assert_eq!(std::fs::read_link(speech.join("识别模型")).unwrap(), dir.parent().unwrap());
    }

    fn here(rel: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)
    }

    #[test]
    fn install_from_files_with_plain_messages() {
        let vision = std::env::var_os("YX_E2E_VISION").map(std::path::PathBuf::from).unwrap_or_else(|| here("tests-e2e/.models-cache/vision"));
        let model = std::env::var_os("YX_MESH_MODEL").map(std::path::PathBuf::from).unwrap_or_else(|| here("crates/vision/tools/tflite2onnx/face_mesh_478.onnx"));
        let lic = std::env::var_os("YX_MESH_LICENSE").map(std::path::PathBuf::from).unwrap_or_else(|| vision.join("licenses/MediaPipe-LICENSE.txt"));
        let other = vision.join("licenses/MODNet-LICENSE.txt");
        if ![&model, &lic, &other].iter().all(|p| p.is_file()) {
            eprintln!("跳过：这台电脑上没有 478 点模型或现版的许可原文");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let m = Models::new(t.path().join("models"), Arc::new(|_: &str, _| {})).unwrap();
        let pack = m.list().into_iter().find(|p| p.id == "face-mesh-478").unwrap();
        assert!(pack.no_url && pack.files.iter().all(|f| f.no_url && !f.installed), "{pack:?}");
        assert_eq!(pack.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["face_mesh_478.onnx", "MediaPipe-LICENSE.txt"]);
        assert!(!m.list().iter().find(|p| p.id == "face-yunet").unwrap().no_url);
        let e = m.download("face-mesh-478").unwrap_err();
        assert!(e.message.contains("没有下载地址") && e.message.contains("从文件装"), "{}", e.message);

        let go = |paths: Vec<std::path::PathBuf>| tauri::async_runtime::block_on(m.install_files("face-mesh-478", paths));
        let junk = t.path().join("随便.txt");
        std::fs::write(&junk, "x").unwrap();
        let e = go(vec![model.clone(), junk]).unwrap_err();
        assert!(e.message.contains("「随便.txt」不是「人脸关键点模型（478 点）」要的文件"), "{}", e.message);
        let e = go(vec![model.clone(), other]).unwrap_err();
        assert!(e.message.contains("「MODNet-LICENSE.txt」是「") && e.message.contains("那一行装"), "{}", e.message);
        let e = go(vec![model.clone()]).unwrap_err();
        assert!(e.message.contains("还缺：MediaPipe-LICENSE.txt"), "{}", e.message);
        assert!(!m.missing("face-mesh").is_empty(), "给错了不该装上");
        go(vec![lic, model]).unwrap();
        assert!(m.missing("face-mesh").is_empty());
        let pack = m.list().into_iter().find(|p| p.id == "face-mesh-478").unwrap();
        assert!(pack.status == "installed" && pack.files.iter().all(|f| f.installed), "{pack:?}");
    }

    #[test]
    fn fonts_pack_names_skipped_optional_and_adds_them_later() {
        let src = here("../字体下载");
        let Ok(rd) = std::fs::read_dir(&src) else {
            eprintln!("跳过：这台电脑上没有 {}", src.display());
            return;
        };
        let all: Vec<std::path::PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| !base(p).starts_with('.')).collect();
        let (late, now): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| base(p).starts_with("SmileySans") || base(p).starts_with("ZCOOLKuaiLe"));
        let t = tempfile::tempdir().unwrap();
        let m = Models::new(t.path().join("models"), Arc::new(|_: &str, _| {})).unwrap();
        let fonts = || m.list().into_iter().find(|p| p.id == "fonts-cn-1").unwrap();
        let skipped = |p: &ModelPack| p.files.iter().filter(|f| f.optional && f.no_url && !f.installed).filter_map(|f| f.title.clone()).collect::<Vec<_>>();
        assert!(!fonts().no_url, "字体包能在线装（只是少两款）");
        assert_eq!(skipped(&fonts()), ["得意黑", "站酷快乐体"]);
        let smiley = fonts().files.into_iter().find(|f| f.name == "SmileySans-Oblique.ttf").unwrap();
        assert_eq!(smiley.title_en.as_deref(), Some("Smiley Sans"));
        tauri::async_runtime::block_on(m.install_files("fonts-cn-1", now)).unwrap();
        assert_eq!((fonts().status, skipped(&fonts())), ("installed", vec!["得意黑".to_string(), "站酷快乐体".to_string()]));
        tauri::async_runtime::block_on(m.install_files("fonts-cn-1", late.clone())).unwrap();
        assert!(skipped(&fonts()).is_empty());
        let e = tauri::async_runtime::block_on(m.install_files("fonts-cn-1", late)).unwrap_err();
        assert!(e.message.contains("已经装好"), "{}", e.message);
    }
}

#[cfg(test)]
mod props_shell_data {
    use super::*;

    fn spec(url: &str, mirrors: Vec<String>, optional: bool) -> yunxin_models::FileSpec {
        yunxin_models::FileSpec {
            url: url.into(), mirrors, size: 1, sha256: "0".repeat(64), archive: yunxin_models::Archive::Plain, strip_prefix: false,
            dest: "a.bin".into(), include: vec![], exclude: vec![], optional, unpacked: vec![],
        }
    }

    #[test]
    fn shell_and_downloader_agree_on_what_cannot_be_downloaded() {
        for url in ["", "https://example.invalid/a.bin"] {
            for mirrors in [vec![], vec!["https://mirror.invalid/a.bin".to_string()]] {
                for optional in [false, true] {
                    let f = spec(url, mirrors.clone(), optional);
                    assert_eq!(!f.optional && no_url(&f), f.offline_only(), "主地址 {url:?} 备用 {mirrors:?} 可选 {optional}");
                    assert_eq!(f.optional && no_url(&f), f.skipped_online());
                }
            }
        }
    }
}
