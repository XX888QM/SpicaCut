
use crate::dirs::{now_ms, write_atomic};
use crate::error::{CmdError, Res};
use crate::projects::Store;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use yunxin_media::{MediaKind, Tools};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    pub path: String,
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    pub has_audio: bool,
    #[serde(default)]
    pub audio_streams: usize,
    pub size: u64,
    pub added_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_in: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_out: Option<i64>,
}

impl MediaItem {
    pub(crate) fn clamp_marks(&mut self) {
        let Some(d) = self.duration.filter(|d| *d > 0).filter(|_| self.kind != "image") else {
            self.mark_in = None;
            self.mark_out = None;
            return;
        };
        self.mark_in = self.mark_in.filter(|a| (0..d).contains(a));
        self.mark_out = self.mark_out.filter(|b| *b > 0).map(|b| b.min(d));
        if let (Some(a), Some(b)) = (self.mark_in, self.mark_out) {
            if a >= b {
                self.mark_out = None;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShotSample {
    pub at: i64,
    pub end: i64,
    pub sharp: f64,
    pub light: f64,
    pub thumb: String,
}

fn shot_thumb(frame: &yunxin_media::Frame) -> Res<String> {
    use base64::Engine as _;
    let (w, h) = (frame.width.div_ceil(5), frame.height.div_ceil(5));
    let rgba: Vec<u8> = frame.data.chunks_exact(frame.width as usize * 4).step_by(5)
        .flat_map(|row| row.chunks_exact(4).step_by(5).flatten().copied()).collect();
    let mut bytes = Vec::new();
    yunxin_render::harness::encode_png(&mut bytes, w, h, &rgba, false)
        .map_err(|e| CmdError::new("preview", e.to_string()))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filmstrip {
    pub path: String,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub times: Vec<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waveform {
    pub peaks: Vec<[i16; 2]>,
    pub per_sec: f64,
}

pub const MEDIA_EXT: [&str; 32] = [
    "mp4", "mov", "m4v", "mkv", "avi", "webm", "mts", "m2ts", "mp3", "wav", "m4a", "aac", "flac",
    "ogg", "jpg", "jpeg", "png", "heic", "webp", "gif", "bmp", "tiff", "aif", "aiff", "caf", "opus",
    "oga", "weba", "qta", "avif", "svg", "ogv",
];

const FOLDER_DEPTH: usize = 6;
const FOLDER_MAX: usize = 1000;

pub(crate) fn visible_path(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || path.to_str()?.len() > 4096 || path.to_str()?.chars().any(char::is_control) {
        return None;
    }
    let mut part = PathBuf::new();
    for component in path.components() {
        if component == std::path::Component::ParentDir || component.as_os_str().to_str()?.starts_with('.') {
            return None;
        }
        part.push(component);
        let metadata = std::fs::symlink_metadata(&part).ok()?;
        if metadata.is_symlink() {
            #[cfg(target_os = "macos")]
            if part != path && (part == Path::new("/tmp") || part == Path::new("/var"))
                && part.canonicalize().ok()? == Path::new("/private").join(part.file_name()?) {
                continue;
            }
            return None;
        }
        #[cfg(target_os = "macos")]
        if (part == path || part.parent() != Some(Path::new("/")))
            && std::os::darwin::fs::MetadataExt::st_flags(&metadata) & 0x8000 != 0 {
            return None;
        }
    }
    path.canonicalize().ok()
}

pub(crate) fn is_media(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn expand_folder(dir: &Path) -> (Vec<PathBuf>, Option<String>) {
    let (files, warning, _) = expand_folder_checked(dir);
    (files, warning)
}

pub(crate) fn expand_folder_checked(dir: &Path) -> (Vec<PathBuf>, Option<String>, bool) {
    fn walk(d: &Path, depth: usize, got: &mut Vec<PathBuf>, other: &mut usize, hidden: &mut usize, deep: &mut bool) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            if e.file_name().to_string_lossy().starts_with('.') {
                *hidden += 1;
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                if depth >= FOLDER_DEPTH {
                    *deep = true;
                } else {
                    walk(&e.path(), depth + 1, got, other, hidden, deep);
                }
            } else if t.is_file() && is_media(&e.path()) {
                got.push(e.path());
            } else {
                *other += 1;
            }
        }
    }
    let (mut got, mut other, mut hidden, mut deep) = (Vec::new(), 0, 0, false);
    walk(dir, 1, &mut got, &mut other, &mut hidden, &mut deep);
    let mut why = Vec::new();
    let truncated = deep || got.len() > FOLDER_MAX;
    if got.len() > FOLDER_MAX {
        why.push(format!("文件太多，只导了前 {FOLDER_MAX} 个，另外 {} 个没导", got.len() - FOLDER_MAX));
        got.truncate(FOLDER_MAX);
    }
    if other > 0 {
        why.push(format!("跳过 {other} 个不是视频、声音、图片的文件"));
    }
    if hidden > 0 {
        why.push(format!("跳过 {hidden} 个隐藏的文件或文件夹"));
    }
    if deep {
        why.push(format!("再往下第 {FOLDER_DEPTH} 层以后的文件夹没看"));
    }
    if got.is_empty() {
        why.insert(0, "这个文件夹里没有能用的视频、声音、图片".into());
    }
    (got, (!why.is_empty()).then(|| why.join("；")), truncated)
}

pub(crate) fn modified_at(file: &Path) -> Option<u64> {
    Some(file.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64)
}

pub(crate) fn digest(path: &Path) -> std::io::Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

pub(crate) fn copy_asset(dir: &Path, src: &Path) -> Res<PathBuf> {
    let assets = dir.join("assets");
    if dir.is_symlink() || assets.is_symlink() {
        return Err(CmdError::invalid("草稿或素材目录不能是符号链接"));
    }
    std::fs::create_dir_all(&assets)?;
    let mut input = std::fs::File::open(src)?;
    let name = assets.join(src.file_name().ok_or_else(|| CmdError::invalid("文件名为空"))?);
    if name.is_symlink() { return Err(CmdError::invalid("素材目标不能是符号链接")); }
    let to = crate::export::unique(name);
    let mut output = std::fs::File::create_new(&to)?;
    if let Err(e) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
        let _ = std::fs::remove_file(&to);
        return Err(e.into());
    }
    Ok(to)
}

pub struct Media {
    store: Arc<Store>,
    cache: PathBuf,
    bundled: Option<PathBuf>,
    tools: OnceLock<Option<Tools>>,
    bin_lock: Mutex<()>,
}

const BIN_FILE: &str = "media.json";

impl Media {
    pub fn new(store: Arc<Store>, cache: PathBuf, bundled: Option<PathBuf>) -> Media {
        Media {
            store,
            cache,
            bundled,
            tools: OnceLock::new(),
            bin_lock: Mutex::new(()),
        }
    }

    pub fn tools(&self) -> Res<&Tools> {
        self.tools
            .get_or_init(|| Tools::locate(self.bundled.as_deref()).ok())
            .as_ref()
            .ok_or_else(|| CmdError::not_ready("找不到 ffmpeg，软件可能没装完整，重新装一次"))
    }

    fn bin_file(&self, id: &str) -> Res<PathBuf> {
        let d = self.store.dir(id)?;
        if !d.is_dir() {
            return Err(CmdError::not_found(format!("找不到这个草稿：{id}")));
        }
        Ok(d.join(BIN_FILE))
    }

    pub fn list(&self, id: &str) -> Res<Vec<MediaItem>> {
        let mut v = self.read_bin(id)?;
        for m in &mut v {
            m.missing = !Path::new(&m.path).is_file();
            m.modified_at = modified_at(Path::new(&m.path));
            m.clamp_marks();
        }
        Ok(v)
    }

    fn read_bin(&self, id: &str) -> Res<Vec<MediaItem>> {
        Ok(match std::fs::read(self.bin_file(id)?) {
            Ok(b) => serde_json::from_slice(&b)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        })
    }

    pub(crate) fn save(&self, id: &str, items: &[MediaItem]) -> Res<()> {
        if !items.is_empty() {
            self.store.keep_started(&self.store.dir(id)?)?;
        }
        let items: Vec<MediaItem> = items.iter().map(|m| MediaItem { missing: false, ..m.clone() }).collect();
        write_atomic(&self.bin_file(id)?, &serde_json::to_vec_pretty(&items)?)?;
        Ok(())
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.bin_lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn probe(&self, path: &Path) -> Res<MediaItem> {
        let info = yunxin_media::probe(self.tools()?, path)?;
        let (width, height) = info.video.as_ref().map(|v| v.display_size()).unzip();
        let kind = match info.kind {
            MediaKind::Video => "video",
            MediaKind::Audio => "audio",
            MediaKind::Image => "image",
        };
        Ok(MediaItem {
            path: path.display().to_string(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            kind: kind.into(),
            duration: (info.kind != MediaKind::Image)
                .then(|| (info.duration * 1_000_000.0).round() as i64),
            width,
            height,
            fps: info
                .video
                .as_ref()
                .filter(|_| info.kind == MediaKind::Video)
                .map(|v| v.fps),
            has_audio: info.audio.is_some(),
            audio_streams: info.audio_streams.len(),
            size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            added_at: now_ms(),
            modified_at: modified_at(path),
            from: None,
            missing: false,
            mark_in: None,
            mark_out: None,
        })
    }

    pub fn import(&self, id: &str, paths: &[String]) -> Res<(Vec<MediaItem>, Vec<Skipped>)> {
        self.import_with(id, paths, false)
    }

    pub fn import_with(&self, id: &str, paths: &[String], copy: bool) -> Res<(Vec<MediaItem>, Vec<Skipped>)> {
        let mut got = Vec::new();
        let mut skipped = Vec::new();
        let mut files: Vec<String> = Vec::new();
        for p in paths {
            let path = Path::new(p);
            if path.is_absolute() && path.is_dir() {
                let (inside, why) = expand_folder(path);
                files.extend(inside.into_iter().map(|f| f.display().to_string()));
                if let Some(message) = why {
                    skipped.push(Skipped {
                        path: p.clone(),
                        message,
                    });
                }
            } else {
                files.push(p.clone());
            }
        }
        for p in &files {
            let path = Path::new(p);
            if !path.is_absolute() {
                skipped.push(Skipped {
                    path: p.clone(),
                    message: "要给完整路径".into(),
                });
                continue;
            }
            match self.probe(path) {
                Ok(item) => got.push(item),
                Err(e) => skipped.push(Skipped {
                    path: p.clone(),
                    message: format!("读不了这个文件：{}", e.message),
                }),
            }
        }
        let _g = self.bin_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut bin = self.list(id)?;
        if !got.is_empty() {
            let dir = self.store.dir(id)?;
            let destination = dir.canonicalize()?;
            let projects = self.store.root().canonicalize()?;
            let mut kept = Vec::new();
            for item in got {
                let src = PathBuf::from(&item.path);
                let real = src.canonicalize()?;
                let owned_elsewhere = real.starts_with(&projects) && !real.starts_with(&destination);
                if !copy && !owned_elsewhere {
                    kept.push(item);
                    continue;
                }
                let assets = dir.join("assets");
                if assets.is_symlink() || dir.is_symlink() {
                    skipped.push(Skipped { path: item.path, message: "草稿或素材目录不能是符号链接".into() });
                } else if real.starts_with(&destination) {
                    kept.push(item);
                } else if let Some(old) = bin.iter().chain(kept.iter()).find(|b| {
                    let copy = Path::new(&b.path);
                    b.from.as_deref() == Some(item.path.as_str()) && !b.missing && b.size == item.size
                        && copy.parent() == Some(assets.as_path()) && !copy.is_symlink()
                        && digest(&src).is_ok_and(|hash| digest(copy).is_ok_and(|saved| hash == saved))
                }) {
                    kept.push(old.clone());
                } else {
                    match copy_asset(&dir, &src) {
                        Ok(to) => kept.push(MediaItem { path: to.display().to_string(), from: Some(item.path.clone()), ..item }),
                        Err(e) => skipped.push(Skipped { path: item.path, message: format!("拷不进草稿：{e}") }),
                    }
                }
            }
            got = kept;
        }
        let out = Self::merge_items(&mut bin, got);
        if !out.is_empty() { self.save(id, &bin)?; }
        Ok((out, skipped))
    }

    pub(crate) fn merge_items(bin: &mut Vec<MediaItem>, got: Vec<MediaItem>) -> Vec<MediaItem> {
        let mut out = Vec::new();
        for item in got {
            match bin.iter_mut().find(|b| b.path == item.path) {
                Some(old) => {
                    *old = MediaItem {
                        name: old.name.clone(),
                        added_at: old.added_at,
                        from: old.from.clone(),
                        mark_in: old.mark_in,
                        mark_out: old.mark_out,
                        ..item
                    };
                    old.clamp_marks();
                    out.push(old.clone());
                }
                None => {
                    bin.push(item.clone());
                    out.push(item);
                }
            }
        }
        out
    }

    pub fn remove(&self, id: &str, path: &str) -> Res<()> {
        let _g = self.bin_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut bin = self.list(id)?;
        bin.retain(|b| b.path != path);
        self.save(id, &bin)
    }

    pub fn set_marks(&self, id: &str, path: &str, mark_in: Option<i64>, mark_out: Option<i64>) -> Res<MediaItem> {
        let _g = self.bin_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut bin = self.list(id)?;
        let item = bin
            .iter_mut()
            .find(|b| b.path == path)
            .ok_or_else(|| CmdError::not_found(format!("素材栏里没有这个文件：{path}")))?;
        item.mark_in = mark_in;
        item.mark_out = mark_out;
        item.clamp_marks();
        let got = item.clone();
        self.save(id, &bin)?;
        Ok(got)
    }

    pub fn shots(&self, id: &str, path: &str) -> Res<Vec<ShotSample>> {
        let unavailable = || CmdError::invalid("素材不可用或已变化，请重新导入视频或图片");
        let mut item = self.read_bin(id)?.into_iter()
            .find(|m| m.path == path && matches!(m.kind.as_str(), "image" | "video"))
            .ok_or_else(unavailable)?;
        item.clamp_marks();
        let file = Path::new(path);
        let real = visible_path(file).filter(|p| p.is_file() && is_media(p)).ok_or_else(unavailable)?;
        let modified = modified_at(&real);
        if real.metadata()?.len() != item.size {
            return Err(unavailable());
        }
        let src = yunxin_media::Source::open(self.tools()?, &real)?;
        let (start, end, count) = match (item.kind.as_str(), src.info().kind) {
            ("image", MediaKind::Image) => (0, 0, 1),
            ("video", MediaKind::Video) => {
                let total = (src.info().duration * 1e6).round() as i64;
                let start = item.mark_in.unwrap_or(0);
                let end = item.mark_out.unwrap_or(total).min((src.video_duration() * 1e6).round() as i64);
                if item.duration != Some(total) || start >= end {
                    return Err(unavailable());
                }
                (start, end, ((end - start) / 2_000_000 + 1).min(7))
            }
            _ => return Err(unavailable()),
        };
        let mut samples = Vec::new();
        for i in 0..count {
            let at = start + (((end - start) as f64 * (i as f64 + 0.5)) / count as f64) as i64;
            let (sharp, light, frame) = yunxin_engine::cover::frame_quality(&src, at as f64 / 1e6)?;
            let at = (frame.t * 1e6).round() as i64;
            if item.kind == "video" && !(start..end).contains(&at) {
                continue;
            }
            samples.push(ShotSample { at, end, sharp, light, thumb: shot_thumb(&frame)? });
        }
        if visible_path(file).as_ref() != Some(&real) || modified_at(&real) != modified || real.metadata()?.len() != item.size {
            return Err(unavailable());
        }
        Ok(samples)
    }

    pub fn thumbs(&self, path: &str, count: u32, max_w: u32, max_h: u32) -> Res<Filmstrip> {
        let f = yunxin_media::filmstrip(
            self.tools()?,
            Path::new(path),
            count.min(200),
            max_w,
            max_h,
            &self.cache,
        )?;
        Ok(Filmstrip {
            path: f.path.display().to_string(),
            thumb_w: f.thumb_w,
            thumb_h: f.thumb_h,
            times: f.times,
        })
    }

    pub fn waveform(&self, path: &str, px_per_sec: f64) -> Res<Waveform> {
        let p = yunxin_media::waveform(self.tools()?, Path::new(path), &self.cache)?;
        let (peaks, per_sec) = p.level_for(px_per_sec.max(0.01));
        Ok(Waveform {
            peaks: peaks.to_vec(),
            per_sec,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shot_samples_respect_bin_marks_and_video_end_without_writing() {
        let tmp = tempfile::Builder::new().prefix("shots-").tempdir().unwrap();
        let store = Arc::new(Store::new(tmp.path().join("P"), tmp.path().join("T")));
        let id = store.create(None, crate::new_project).unwrap().id;
        let media = Media::new(store.clone(), tmp.path().join("cache"), None);
        let file = tmp.path().join("sample.mp4");
        let path = file.display().to_string();
        assert!(std::process::Command::new(&media.tools().unwrap().ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25:duration=4",
                "-f", "lavfi", "-i", "sine=duration=6", "-pix_fmt", "yuv420p"])
            .arg(&file).status().unwrap().success());
        assert!(media.shots(&id, &path).is_err());
        media.import(&id, std::slice::from_ref(&path)).unwrap();
        media.set_marks(&id, &path, Some(1_000_000), Some(5_000_000)).unwrap();
        let bin = media.bin_file(&id).unwrap();
        let before = std::fs::read(&bin).unwrap();
        let samples = media.shots(&id, &path).unwrap();
        assert!(samples.len() >= 2 && samples.len() <= 7);
        assert!(samples.iter().all(|s| (1_000_000..4_000_000).contains(&s.at)
            && s.end == 4_000_000 && s.sharp > 0.0 && (0.0..=1.0).contains(&s.light)));
        assert!(samples.iter().all(|s| s.thumb.starts_with("data:image/png;base64,iVBORw0KGgo")));
        assert_ne!(samples[0].thumb, samples[1].thumb);
        assert_eq!(before, std::fs::read(&bin).unwrap());
        media.set_marks(&id, &path, Some(4_500_000), None).unwrap();
        assert!(media.shots(&id, &path).is_err());
    }

    #[test]
    fn media_from_another_draft_survives_moving_its_owner_to_trash() {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let media = Media::new(store.clone(), t.path().join("cache"), None);
        let source = store.create(Some("原草稿"), crate::new_project).unwrap();
        let target = store.begin().unwrap();
        let image = Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/icon.png");
        let src = copy_asset(Path::new(&source.dir), &image).unwrap();
        let paths = [src.display().to_string(), image.display().to_string()];
        let (got, _) = media.import_with(&target.id, &paths, false).unwrap();
        assert_eq!(got.len(), 2);
        assert!(Path::new(&got[0].path).starts_with(Path::new(&target.dir).join("assets")));
        assert_eq!(got[1].path, paths[1]);
        store.delete(&source.id).unwrap();
        assert!(!src.exists());
        assert!(media.list(&target.id).unwrap().iter().all(|m| !m.missing));
        assert!(media.probe(Path::new(&got[0].path)).is_ok());
    }

    #[test]
    fn marks_persist_clear_and_clamp() {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(None, crate::new_project).unwrap().id;
        let open = || Media::new(store.clone(), t.path().join("cache"), None);
        let file = t.path().join("a.mp4");
        std::fs::write(&file, b"x").unwrap();
        let path = file.display().to_string();
        let raw = |dur: i64| format!(r#"[{{"path":{path:?},"name":"a.mp4","kind":"video","duration":{dur},"hasAudio":true,"size":1,"addedAt":1}}]"#);
        let bin = store.dir(&id).unwrap().join("media.json");
        std::fs::write(&bin, raw(10_000_000)).unwrap();
        let m = open();
        assert_eq!((m.list(&id).unwrap()[0].mark_in, m.list(&id).unwrap()[0].mark_out), (None, None));
        m.set_marks(&id, &path, Some(2_000_000), Some(7_500_000)).unwrap();
        let again = open();
        let got = &again.list(&id).unwrap()[0];
        assert_eq!((got.mark_in, got.mark_out), (Some(2_000_000), Some(7_500_000)));
        assert!(again.set_marks(&id, "/没有.mp4", None, None).is_err());
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&bin).unwrap()).unwrap();
        v[0]["duration"] = 5_000_000.into();
        std::fs::write(&bin, serde_json::to_vec(&v).unwrap()).unwrap();
        let got = &open().list(&id).unwrap()[0].clone();
        assert_eq!((got.mark_in, got.mark_out), (Some(2_000_000), Some(5_000_000)));
        let r = open().set_marks(&id, &path, Some(9_000_000), Some(-5)).unwrap();
        assert_eq!((r.mark_in, r.mark_out), (None, None));
        let r = open().set_marks(&id, &path, Some(4_000_000), Some(3_000_000)).unwrap();
        assert_eq!((r.mark_in, r.mark_out), (Some(4_000_000), None));
        let m = open();
        m.set_marks(&id, &path, Some(1), Some(2_000_000)).unwrap();
        m.remove(&id, &path).unwrap();
        assert!(!std::fs::read_to_string(&bin).unwrap().contains("markIn"));
        std::fs::write(&bin, raw(5_000_000)).unwrap();
        assert_eq!(open().list(&id).unwrap()[0].mark_in, None);
    }

    #[test]
    fn reimport_reprobes_a_replaced_file_and_persists_clamped_marks() {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(None, crate::new_project).unwrap().id;
        let open = || Media::new(store.clone(), t.path().join("cache"), None);
        let m = open();
        let file = t.path().join("音频.wav");
        let path = file.display().to_string();
        let replace = |seconds| {
            assert!(std::process::Command::new(&m.tools().unwrap().ffmpeg)
                .args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("sine=duration={seconds}")])
                .arg(&file).status().unwrap().success());
            m.import(&id, std::slice::from_ref(&path)).unwrap().0.remove(0)
        };
        let first = replace(10);
        m.set_marks(&id, &path, Some(7_000_000), Some(9_000_000)).unwrap();
        let short = replace(5);
        assert_eq!((short.duration, short.mark_in, short.mark_out), (Some(5_000_000), None, Some(5_000_000)));
        assert!(short.size < first.size);
        assert_eq!(short.added_at, first.added_at);
        assert_eq!(open().list(&id).unwrap(), [short]);
    }

    #[test]
    fn import_probes_dedupes_and_skips() {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(None, crate::new_project).unwrap().id;
        let m = Media::new(
            store,
            t.path().join("cache"),
            Some(PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/binaries"
            ))),
        );
        let Ok(tools) = m.tools() else { return };
        let clip = t.path().join("a.mp4");
        let ok = std::process::Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=25:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=1",
                "-shortest",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&clip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let paths = vec![
            clip.display().to_string(),
            "/没有/这个.mp4".into(),
            "相对.mp4".into(),
        ];
        let (got, skipped) = m.import(&id, &paths).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(skipped.len(), 2);
        assert_eq!(
            (
                got[0].kind.as_str(),
                got[0].width,
                got[0].height,
                got[0].has_audio
            ),
            ("video", Some(320), Some(240), true)
        );
        assert!((got[0].duration.unwrap() - 1_000_000).abs() < 100_000);
        m.import(&id, &paths[..1]).unwrap();
        assert_eq!(m.list(&id).unwrap().len(), 1);
        let w = m.waveform(&paths[0], 50.0).unwrap();
        assert!(!w.peaks.is_empty());
        m.remove(&id, &paths[0]).unwrap();
        assert!(m.list(&id).unwrap().is_empty());

        let f = t.path().join("素材夹");
        std::fs::create_dir_all(f.join("子/.藏")).unwrap();
        std::fs::copy(&clip, f.join("子/b.MP4")).unwrap();
        std::fs::copy(&clip, f.join("子/.藏/c.mp4")).unwrap();
        std::fs::write(f.join("说明.txt"), b"x").unwrap();
        std::fs::write(f.join(".DS_Store"), b"x").unwrap();
        let (got, skipped) = m.import(&id, &[f.display().to_string()]).unwrap();
        assert_eq!(got.len(), 1);
        assert!(got[0].path.ends_with("子/b.MP4"));
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].path, f.display().to_string());
        assert!(
            skipped[0].message.contains("1 个不是视频")
                && skipped[0].message.contains("2 个隐藏"),
            "{}",
            skipped[0].message
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn folder_import_decodes_avif_svg_and_ogg_video() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("素材");
        std::fs::create_dir(&dir).unwrap();
        let store = Arc::new(Store::new(tmp.path().join("P"), tmp.path().join("T")));
        let id = store.create(None, crate::new_project).unwrap().id;
        let media = Media::new(store, tmp.path().join("cache"), Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries")));
        let tools = media.tools().unwrap();
        let svg = dir.join("test.svg");
        std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="red"/></svg>"#).unwrap();
        let avif = dir.join("test.avif");
        let image = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ui/src/api/mock-media/t5.jpg");
        assert!(std::process::Command::new("/usr/bin/sips").args(["-s", "format", "avif"]).arg(image).arg("--out").arg(&avif).output().unwrap().status.success());
        assert!(std::process::Command::new(&tools.ffmpeg).args(["-v","error","-f","lavfi","-i","color=red:size=80x40:duration=0.25","-c:v","libvpx","-f","ogg"]).arg(dir.join("test.ogv")).status().unwrap().success());
        let (items, skipped) = media.import(&id, &[dir.display().to_string()]).unwrap();
        assert_eq!(items.len(), 3, "{skipped:?}");
        assert_eq!(items.iter().filter(|m| m.kind == "image").count(), 2);
        for item in items {
            let info = yunxin_media::probe(tools, Path::new(&item.path)).unwrap();
            assert!(std::process::Command::new(&tools.ffmpeg).args(["-v","error","-i"]).arg(info.decode_path).args(["-frames:v","1","-f","null","-"]).status().unwrap().success());
        }
    }

    #[cfg(unix)]
    #[test]
    fn copied_assets_never_follow_directory_or_file_links() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("draft");
        let src = temp.path().join("source.mp4");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(&src, b"video").unwrap();
        let assets = dir.join("assets");
        std::os::unix::fs::symlink(temp.path(), &assets).unwrap();
        assert!(copy_asset(&dir, &src).is_err());
        std::fs::remove_file(&assets).unwrap();
        std::fs::create_dir(&assets).unwrap();
        let outside = temp.path().join("outside");
        let link = assets.join("source.mp4");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(copy_asset(&dir, &src).is_err());
        assert!(link.is_symlink() && !outside.exists());
    }

    #[test]
    fn empty_folder_says_so() {
        let t = tempfile::tempdir().unwrap();
        let (got, why) = expand_folder(t.path());
        assert!(got.is_empty());
        assert!(why.unwrap().contains("没有能用的"));
    }
}
