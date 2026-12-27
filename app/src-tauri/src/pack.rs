
use crate::dirs::{now_ms, write_atomic};
use crate::error::{CmdError, Res};
use crate::projects::PROJECT_FILE;
use crate::App;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const MARK: &str = "打包说明.json";
const SKIP: &[&str] = &[PROJECT_FILE, "media.json", MARK, ".yunxin/history.json", ".yunxin/history-backups", ".yunxin/versions", ".yunxin/proxy", ".yunxin/try", "chat.json"];
const DROP_ON_OPEN: &[&str] = &[".yunxin/history.json", ".yunxin/history-backups", ".yunxin/proxy", ".yunxin/try", "chat.json"];
const SEPARATED: &str = ".yunxin/separated.json";
const OPENING: &str = "project.yxproj.opening";
pub(crate) const FOREIGN: &str = "包外文件";
const MAX_ENTRIES: usize = 50_000;
const SPARE: u64 = 1 << 30;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub name: String,
    pub bytes: u64,
    pub files: usize,
    pub outside: usize,
    pub missing: Vec<String>,
    pub fonts: Vec<String>,
    pub masked: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Packed {
    pub path: String,
    pub bytes: u64,
    pub missing: Vec<String>,
    pub fonts: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub id: String,
    pub name: String,
    pub missing: Vec<String>,
    pub fonts: Vec<String>,
}

struct Gathered {
    name: String,
    files: Vec<(PathBuf, String)>,
    project: Value,
    media: Option<Value>,
    versions: Vec<(String, Vec<u8>)>,
    missing: Vec<String>,
    masked: Vec<String>,
    fonts: Vec<String>,
    fonts_in: bool,
    outside: usize,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}
fn begin() -> Res<Busy> {
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err(CmdError::busy("正在打包（或打开）另一个，等它做完"));
    }
    STOP.store(false, Ordering::SeqCst);
    Ok(Busy)
}

pub fn cancel() {
    STOP.store(true, Ordering::SeqCst);
}

fn stopped() -> Res<()> {
    if STOP.load(Ordering::SeqCst) {
        return Err(CmdError::new("cancelled", "停下了，做了一半的已经删掉"));
    }
    Ok(())
}

struct Prog<'a> {
    app: &'a App,
    phase: &'static str,
    done: u64,
    total: u64,
    said: u64,
}
impl Prog<'_> {
    fn add(&mut self, n: u64) {
        self.done += n;
        let at = self.done * 1000 / self.total.max(1);
        if at > self.said || self.done == self.total {
            self.said = at;
            (self.app.emit)("pack:progress", json!({ "phase": self.phase, "done": self.done, "total": self.total }));
        }
    }
}

fn pump(from: &mut dyn Read, to: &mut dyn Write, p: &mut Prog) -> Res<()> {
    let mut buf = vec![0u8; 1 << 20];
    loop {
        stopped()?;
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n])?;
        p.add(n as u64);
    }
}

fn skipped(rel: &str) -> bool {
    let rel = rel.to_lowercase();
    rel.rsplit('/').next() == Some(".ds_store") || SKIP.iter().map(|s| s.to_lowercase()).any(|s| rel == s || rel.starts_with(&format!("{s}/")))
}

fn walk(dir: &Path, base: &Path, base_real: &Path, out: &mut Vec<(PathBuf, String)>) -> Res<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        if target(base, &rel).is_none() {
            return Err(CmdError::invalid("草稿内的文件名包含无效路径"));
        }
        if skipped(&rel) {
            continue;
        }
        let ft = e.file_type()?;
        if ft.is_dir() {
            walk(&p, base, base_real, out)?;
        } else if ft.is_file() {
            out.push((p, rel));
        } else if ft.is_symlink() {
            if let Ok(real) = std::fs::canonicalize(&p) {
                if real.is_file() && real.strip_prefix(base_real).is_ok_and(|p| !skipped(&p.to_string_lossy().replace('\\', "/"))) {
                    out.push((real, rel));
                }
            }
        }
    }
    Ok(())
}

fn each_str(v: &mut Value, key: &str, f: &mut dyn FnMut(&str, &str) -> Option<String>) {
    match v {
        Value::String(s) => {
            if let Some(n) = f(key, s) {
                *s = n;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| each_str(x, key, f)),
        Value::Object(o) => o.iter_mut().for_each(|(k, x)| each_str(x, k, f)),
        _ => {}
    }
}

pub(crate) fn each_resource(v: &mut Value, owner: &str, f: &mut dyn FnMut(&str) -> Option<String>) {
    resources(v, owner, Some(crate::media::is_media), f);
}

pub(crate) fn packed_media(p: &Path) -> bool {
    crate::media::is_media(p) || p.extension().and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "tif" | "heif" | "mpg" | "mpeg"))
}

pub(crate) fn packed_resources(v: &mut Value, owner: &str, f: &mut dyn FnMut(&str) -> Option<String>) {
    resources(v, owner, Some(packed_media), f);
}

fn resources(v: &mut Value, owner: &str, strict: Option<fn(&Path) -> bool>, f: &mut dyn FnMut(&str) -> Option<String>) {
    if let Value::Array(items) = v {
        for item in items {
            resources(item, owner, strict, f);
        }
        return;
    }
    if let (None, Value::String(s), "photos" | "logo" | "media") = (strict, &mut *v, owner) {
        let lines: Vec<String> = s.split('\n').map(|l| f(l).unwrap_or_else(|| l.to_string())).collect();
        *s = lines.join("\n");
        return;
    }
    let Some(obj) = v.as_object_mut() else { return };
    let key = match owner {
        "source" => match obj.get("type").and_then(Value::as_str) {
            Some("image" | "video" | "audio" | "freeze") => "path",
            Some("sticker") => "name",
            _ => "",
        },
        "background" | "photos" | "logo" | "media" | "bin" => "path",
        "cover" => "image",
        "layers" => "subject",
        "visual" => "lut",
        "fonts" | "matte" => "file",
        "clips" => "face_points",
        _ => "",
    };
    if let Some(Value::String(s)) = obj.get_mut(key) {
        let path = Path::new(s);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let allowed = match owner {
            "fonts" => matches!(ext.as_str(), "otf" | "ttf" | "ttc" | "woff" | "woff2"),
            "visual" => matches!(ext.as_str(), "cube" | "clf" | "ctf"),
            "clips" => ext == "json" && path.starts_with(".yunxin/faces") && !path.components().any(|c| c == std::path::Component::ParentDir),
            _ => !key.is_empty() && strict.is_some_and(|media| media(path)),
        };
        if strict.is_none() || (allowed && !s.contains('\n') && s.len() < 4096) {
            if let Some(new) = f(s) {
                *s = new;
            }
        }
    }
    if owner == "bin" { return; }
    for (field, child) in obj {
        if matches!(field.as_str(), "stage" | "tracks" | "clips" | "source" | "visual" | "matte" | "background" | "cover" | "designs" | "layers" | "timelines" | "body" | "fonts" | "params" | "fill" | "make" | "input" | "photos" | "logo" | "media") {
            resources(child, field, strict, f);
        }
    }
}

pub(crate) fn location(dir: &Path, s: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in dir.join(s).components() {
        if part == std::path::Component::ParentDir {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out
}

fn free_rel(taken: &mut BTreeSet<String>, folder: &str, file: &Path) -> String {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "素材".into());
    let ext = file.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let rel = (1..)
        .map(|n| if n == 1 { format!("{folder}/{stem}{ext}") } else { format!("{folder}/{stem} ({n}){ext}") })
        .find(|r| !taken.contains(&crate::export::path_key(r)))
        .unwrap_or_default();
    taken.insert(crate::export::path_key(&rel));
    rel
}

fn fonts_of(fams: &BTreeSet<String>) -> Vec<(PathBuf, String)> {
    if fams.is_empty() {
        return vec![];
    }
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut out: BTreeMap<PathBuf, String> = BTreeMap::new();
    for f in db.faces() {
        let fontdb::Source::File(p) = &f.source else { continue };
        if p.starts_with("/System/") {
            continue;
        }
        if let Some((fam, _)) = f.families.iter().find(|(n, _)| fams.contains(n)) {
            out.insert(p.clone(), fam.clone());
        }
    }
    out.into_iter().collect()
}

pub(crate) fn version_files(root: &Path) -> Res<Vec<(PathBuf, String)>> {
    let dir = crate::history::dir_of(root);
    if !dir.exists() || dir.is_symlink() || root.join(".yunxin").is_symlink() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for item in std::fs::read_dir(&dir)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().to_string();
        if item.file_type()?.is_file() && name.strip_suffix(".json").is_some_and(crate::history::is_snap) {
            files.push((item.path(), format!("{}/{name}", crate::history::DIR)));
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(files)
}

fn gather(app: &App, id: &str, history: bool, with_fonts: bool) -> Res<Gathered> {
    gather_with(app, id, history, with_fonts, fonts_of)
}

fn gather_with(app: &App, id: &str, history: bool, with_fonts: bool, local_fonts: fn(&BTreeSet<String>) -> Vec<(PathBuf, String)>) -> Res<Gathered> {
    let mut project = app.store.read(id)?;
    let mut masked = Vec::new();
    masked_names(&yunxin_core::Project::from_value(project.clone())?, &mut masked);
    let mut families = BTreeSet::new();
    let mut note_font = |k: &str, s: &str| {
        if k == "font" && !s.is_empty() {
            families.insert(s.to_string());
        }
        None
    };
    each_str(&mut project, "", &mut note_font);
    let dir = app.store.dir(id)?;
    let real = std::fs::canonicalize(&dir)?;
    let mut files = Vec::new();
    walk(&dir, &dir, &real, &mut files)?;
    let mut taken: BTreeSet<String> = files.iter().map(|f| crate::export::path_key(&f.1)).collect();
    let mut media: Option<Value> = std::fs::read(dir.join("media.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let (mut outside, mut missing) = (BTreeMap::<PathBuf, String>::new(), BTreeSet::<String>::new());
    let mut fix = |s: &str| -> Option<String> {
        let p = Path::new(s);
        let full = dir.join(p);
        match std::fs::canonicalize(&full) {
            Ok(c) if c.is_file() => match c.strip_prefix(&real) {
                Ok(inner) => p.is_absolute().then(|| inner.to_string_lossy().replace('\\', "/")),
                Err(_) => {
                    let rel = outside.entry(c.clone()).or_insert_with(|| free_rel(&mut taken, "media", &c)).clone();
                    Some(rel)
                }
            },
            _ => {
                let path = location(&dir, s);
                let key = path.strip_prefix(&dir).unwrap_or(&path).to_string_lossy().into_owned();
                missing.insert(key.clone());
                (key != s).then_some(key)
            }
        }
    };
    packed_resources(&mut project, "", &mut fix);
    if let Some(m) = media.as_mut() {
        for item in m.as_array_mut().into_iter().flatten() {
            if let Some(fields) = item.as_object_mut() {
                fields.remove("from");
            }
        }
        packed_resources(m, "bin", &mut fix);
    }
    let mut versions = Vec::new();
    let snapshots = version_files(&dir)?;
    if history {
        for (file, rel) in snapshots {
            let (at, reason, manual, doc) = crate::history::load(&file).map_err(|e| CmdError::invalid(format!("历史版本读不了：{rel}，{e}")))?;
            masked_names(&doc, &mut masked);
            let mut doc = serde_json::to_value(doc)?;
            each_str(&mut doc, "", &mut note_font);
            packed_resources(&mut doc, "", &mut fix);
            versions.push((rel, serde_json::to_vec(&json!({ "at": at, "reason": reason, "manual": manual, "project": doc }))?));
        }
    } else {
        for (file, _) in snapshots {
            let Ok((_, _, _, doc)) = crate::history::load(&file) else { continue };
            for clip in doc.all_clips().into_iter().filter(|c| c.face_mask.is_some()) {
                let Some(src) = clip.source.path().and_then(|s| dir.join(s).canonicalize().ok()) else { continue };
                let inside = src.strip_prefix(&real).is_ok_and(|p| taken.contains(&crate::export::path_key(&p.to_string_lossy())));
                if inside || outside.contains_key(&src) {
                    let name = yunxin_core::query::display_name(clip);
                    if !masked.contains(&name) {
                        masked.push(name);
                    }
                }
            }
        }
    }
    let n_out = outside.len();
    files.extend(outside);
    let mut fonts = Vec::new();
    for (src, fam) in local_fonts(&families) {
        if with_fonts {
            files.push((src.clone(), free_rel(&mut taken, "fonts", &src)));
        }
        if !fonts.contains(&fam) {
            fonts.push(fam);
        }
    }
    let name = project["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(id).to_string();
    Ok(Gathered { name, files, project, media, versions, missing: missing.into_iter().collect(), masked, fonts, fonts_in: with_fonts, outside: n_out })
}

impl Gathered {
    fn bundled_fonts(&self) -> Vec<String> {
        if self.fonts_in { self.fonts.clone() } else { vec![] }
    }
}

fn json_bytes(g: &Gathered) -> Res<Vec<(String, Vec<u8>)>> {
    let mut v = vec![(PROJECT_FILE.to_string(), serde_json::to_vec_pretty(&g.project)?)];
    if let Some(m) = &g.media {
        v.push(("media.json".into(), serde_json::to_vec_pretty(m)?));
    }
    let note = json!({ "what": format!("{} 打包的草稿，请在首页点「打开打包的草稿」选这个包", crate::PRODUCT_NAME), "name": g.name, "madeAt": now_ms(),
        "version": env!("CARGO_PKG_VERSION"), "missing": g.missing, "fonts": g.bundled_fonts() });
    v.extend(g.versions.iter().cloned());
    v.push((MARK.into(), serde_json::to_vec_pretty(&note)?));
    Ok(v)
}

pub fn plan(app: &App, id: &str, history: bool, fonts: bool) -> Res<Plan> {
    let g = gather(app, id, history, fonts)?;
    let jsons = json_bytes(&g)?;
    let bytes = g.files.iter().map(|f| std::fs::metadata(&f.0).map(|m| m.len()).unwrap_or(0)).sum::<u64>()
        + jsons.iter().map(|j| j.1.len() as u64).sum::<u64>();
    Ok(Plan { name: g.name, bytes, files: g.files.len() + jsons.len(), outside: g.outside, missing: g.missing, fonts: g.fonts, masked: g.masked })
}

fn masked_names(p: &yunxin_core::Project, out: &mut Vec<String>) {
    for name in yunxin_engine::out::masked_names(p, true) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
}

fn safe_name(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .take(60)
        .collect();
    let n = n.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).trim_end().to_string();
    if n.is_empty() { "草稿".into() } else { n }
}

fn free_out(into: &Path, stem: &str, ext: &str) -> PathBuf {
    (1..)
        .map(|n| into.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} {n}{ext}") }))
        .find(|p| p.symlink_metadata().is_err())
        .expect("总有不重名的")
}

pub fn pack(app: &App, id: &str, into: &Path, zip: bool, history: bool, fonts: bool, masks_ok: bool) -> Res<Packed> {
    if !into.is_absolute() || !into.is_dir() {
        return Err(CmdError::invalid("要选一个放包的文件夹"));
    }
    let _busy = begin()?;
    let g = gather(app, id, history, fonts)?;
    if !g.masked.is_empty() && !masks_ok {
        return Err(CmdError::invalid(format!(
            "这几段打了人脸码：{}。打包会把没打码的原视频整份放进包里，对方直接播原视频就会露脸。没打包：要用户在打包框里确认了才打",
            g.masked.join("、")
        )));
    }
    let stem = safe_name(&g.name);
    let out = free_out(into, &stem, if zip { ".zip" } else { "" });
    let staging = tempfile::Builder::new().prefix(".yx-packing-").tempdir_in(into)?;
    let tmp = staging.path().join("draft");
    let jsons = json_bytes(&g)?;
    let total = g.files.iter().map(|f| std::fs::metadata(&f.0).map(|m| m.len()).unwrap_or(0)).sum::<u64>()
        + jsons.iter().map(|j| j.1.len() as u64).sum::<u64>();
    let mut p = Prog { app, phase: "pack", done: 0, total, said: 0 };
    (|| -> Res<()> {
        if zip {
            let zerr = |e: zip::result::ZipError| CmdError::new("io", format!("zip 没打成：{e}"));
            let mut z = zip::ZipWriter::new(File::create(&tmp)?);
            let put = |z: &mut zip::ZipWriter<File>, rel: &str, size: u64, deflate: bool| {
                let how = if deflate { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
                let opt = zip::write::SimpleFileOptions::default().compression_method(how).large_file(size >= u32::MAX as u64);
                z.start_file(format!("{stem}/{rel}"), opt).map_err(zerr)
            };
            for (src, rel) in &g.files {
                let size = std::fs::metadata(src)?.len();
                let deflate = !matches!(Path::new(rel).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
                    Some("mp4" | "mov" | "m4v" | "m4a" | "mp3" | "aac" | "jpg" | "jpeg" | "png" | "heic" | "webp" | "gif" | "webm" | "mkv"));
                put(&mut z, rel, size, deflate)?;
                pump(&mut File::open(src)?, &mut z, &mut p)?;
            }
            for (rel, bytes) in &jsons {
                put(&mut z, rel, bytes.len() as u64, true)?;
                z.write_all(bytes)?;
                p.add(bytes.len() as u64);
            }
            z.finish().map_err(zerr)?;
        } else {
            std::fs::create_dir(&tmp)?;
            for (src, rel) in &g.files {
                stopped()?;
                let to = tmp.join(rel);
                std::fs::create_dir_all(to.parent().unwrap_or(&tmp))?;
                p.add(std::fs::copy(src, &to)?);
            }
            for (rel, bytes) in &jsons {
                std::fs::create_dir_all(tmp.join(rel).parent().unwrap_or(&tmp))?;
                std::fs::write(tmp.join(rel), bytes)?;
                p.add(bytes.len() as u64);
            }
        }
        stopped()?;
        if out.symlink_metadata().is_ok() {
            return Err(CmdError::invalid("打包期间目录中出现了同名文件，请重新打包"));
        }
        std::fs::rename(&tmp, &out)?;
        Ok(())
    })()?;
    let fonts = g.bundled_fonts();
    Ok(Packed { path: out.display().to_string(), bytes: total, missing: g.missing, fonts })
}

fn fresh(app: &App) -> Res<(String, PathBuf)> {
    std::fs::create_dir_all(app.store.root())?;
    let mut stamp = now_ms();
    loop {
        let id = format!("p{stamp}");
        let dir = app.store.root().join(&id);
        if !dir.exists() && !app.store.trash_root().join(&id).exists() {
            std::fs::create_dir(&dir)?;
            return Ok((id, dir));
        }
        stamp += 1;
    }
}

fn rel_in(path: &str) -> Option<&str> {
    path.strip_suffix(PROJECT_FILE).filter(|pre| pre.is_empty() || (pre.ends_with('/') && pre.matches('/').count() == 1))
}

fn target(dir: &Path, rel: &str) -> Option<PathBuf> {
    if rel.split('/').any(|part| part.is_empty() || matches!(part, "." | "..") || part.contains([':', '\\', '\0'])) {
        return None;
    }
    Some(dir.join(if rel == PROJECT_FILE { OPENING } else { rel }))
}

fn copy_in(src: &Path, dir: &Path, app: &App) -> Res<()> {
    let has_project = |d: &Path| {
        !d.is_symlink()
            && d.join(PROJECT_FILE)
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_file())
    };
    let root = if has_project(src) {
        src.to_path_buf()
    } else {
        std::fs::read_dir(src)?
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|ft| ft.is_dir()))
            .map(|e| e.path())
            .find(|p| has_project(p))
            .ok_or_else(|| CmdError::invalid("这个文件夹里没有打包的草稿（找不到 project.yxproj）"))?
    };
    let root_real = std::fs::canonicalize(&root)?;
    let mut files = Vec::new();
    walk(&root, &root, &root_real, &mut files)?;
    files.extend(version_files(&root)?);
    files.push((root.join(PROJECT_FILE), PROJECT_FILE.into()));
    let media_file = root.join("media.json");
    if media_file.symlink_metadata().is_ok_and(|m| m.file_type().is_file()) {
        files.push((media_file, "media.json".into()));
    }
    let total = files.iter().map(|f| std::fs::metadata(&f.0).map(|m| m.len()).unwrap_or(0)).sum();
    room(dir, total)?;
    let mut p = Prog { app, phase: "open", done: 0, total, said: 0 };
    for (from, rel) in files {
        stopped()?;
        let Some(to) = target(dir, &rel) else { continue };
        std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
        pump(&mut File::open(from)?, &mut File::create_new(to)?, &mut p)?;
    }
    Ok(())
}

fn unzip_in(src: &Path, dir: &Path, app: &App) -> Res<()> {
    let zerr = |e: zip::result::ZipError| CmdError::invalid(format!("这个 zip 打不开：{e}"));
    let mut z = zip::ZipArchive::new(File::open(src)?).map_err(zerr)?;
    let pre = z
        .file_names()
        .filter_map(rel_in)
        .min_by_key(|p| p.len())
        .map(str::to_string)
        .ok_or_else(|| CmdError::invalid("这个 zip 里没有打包的草稿（找不到 project.yxproj）"))?;
    if z.len() > MAX_ENTRIES {
        return Err(CmdError::invalid(format!("这个 zip 里有 {} 个文件，太多了，不像是打包的草稿，没有打开", z.len())));
    }
    let mut total: u64 = 0;
    for i in 0..z.len() {
        total = total.saturating_add(z.by_index_raw(i).map(|f| f.size()).unwrap_or(0));
    }
    room(dir, total)?;
    let mut p = Prog { app, phase: "open", done: 0, total, said: 0 };
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(zerr)?;
        let Some(name) = f.enclosed_name() else { continue };
        let name = name.to_string_lossy().replace('\\', "/");
        let Some(rel) = name.strip_prefix(&pre).filter(|r| !r.is_empty()) else { continue };
        let version = rel.strip_prefix(".yunxin/versions/").and_then(|n| n.strip_suffix(".json")).is_some_and(crate::history::is_snap);
        if f.is_dir() || (!version && rel != PROJECT_FILE && rel != "media.json" && skipped(rel)) {
            continue;
        }
        let Some(to) = target(dir, rel) else { continue };
        std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
        let (declared, before) = (f.size(), p.done);
        pump(&mut (&mut f).take(declared.saturating_add(1)), &mut File::create_new(&to)?, &mut p)?;
        if p.done - before > declared {
            return Err(CmdError::invalid("包里有文件解开比它写的大小大，可能是坏的或被改过的包，没有打开"));
        }
    }
    Ok(())
}

fn drop_risky(dir: &Path) -> Res<()> {
    for rel in DROP_ON_OPEN {
        let p = dir.join(rel);
        match p.symlink_metadata() {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&p)?,
            Ok(_) => std::fs::remove_file(&p)?,
            Err(_) => {}
        }
    }
    Ok(())
}

fn fits(need: u64, free: u64) -> Res<()> {
    if free.saturating_sub(need) < SPARE {
        let gb = |n: u64| format!("{:.1} GB", n as f64 / 1e9);
        return Err(CmdError::invalid(format!("这个包打开要 {}，放草稿的硬盘只剩 {}（还要留 1 GB 给导出、存盘），先腾出地方再打开", gb(need), gb(free))));
    }
    Ok(())
}

fn room(dir: &Path, need: u64) -> Res<()> {
    fits(need, fs4::available_space(dir)?)
}

fn confine(dir: &Path, real: &Path, s: &str) -> Option<String> {
    let p = Path::new(s);
    let plain = p.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
    if plain && std::fs::canonicalize(dir.join(p)).map_or(true, |c| c.starts_with(real)) {
        return None;
    }
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "文件".into());
    Some(format!("{FOREIGN}/{name}"))
}

fn bundled_fonts(dir: &Path) -> Vec<(String, String)> {
    let from = dir.join("fonts");
    if !from.symlink_metadata().is_ok_and(|m| m.file_type().is_dir()) {
        return vec![];
    }
    let mut entries: Vec<_> = std::fs::read_dir(&from).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let mut lib = yunxin_render_text::FontLib::new();
    let mut got = Vec::new();
    for e in entries {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() || !ft.is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let ext = Path::new(&name).extension().and_then(|x| x.to_str()).map(str::to_ascii_lowercase);
        if !matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc")) {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        if meta.len() == 0 || meta.len() > (128 << 20) {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        if ttf_parser::Face::parse(&bytes, 0).is_err() {
            continue;
        }
        for family in lib.load_bytes(&name, bytes).unwrap_or_default() {
            got.push((family, format!("fonts/{name}")));
        }
    }
    got
}

fn attach_fonts(doc: &mut Value, fonts: &[(String, String)]) -> bool {
    let mut changed = false;
    for (family, file) in fonts {
        let list = doc.get_mut("fonts").and_then(Value::as_array_mut);
        if list.as_ref().is_some_and(|l| l.iter().any(|f| f["family"] == *family && f["file"] == *file)) {
            continue;
        }
        let item = json!({ "family": family, "file": file });
        match list {
            Some(l) => l.push(item),
            None => doc["fonts"] = json!([item]),
        }
        changed = true;
    }
    changed
}

fn finish(app: &App, dir: &Path, name: Option<&str>) -> Res<(String, Vec<String>, Vec<String>)> {
    let opening = dir.join(OPENING);
    let mut doc: Value = yunxin_core::io::read_json(std::fs::read(&opening)?)?;
    yunxin_core::Project::from_json(&doc.to_string()).map_err(|e| CmdError::invalid(format!("包里的草稿读不懂：{}", e.message)))?;
    let want: String = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .or_else(|| doc["name"].as_str())
        .unwrap_or("打开的草稿")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let names: Vec<String> = app.store.list().into_iter().map(|p| p.name).collect();
    let name = (1..)
        .map(|n| if n == 1 { want.clone() } else { format!("{want} {n}") })
        .find(|n| !names.contains(n))
        .unwrap_or_default();
    doc["name"] = Value::String(name.clone());
    let real = std::fs::canonicalize(dir)?;
    let fonts = bundled_fonts(dir);
    let mut missing = BTreeMap::new();
    let mut foreign = BTreeMap::new();
    let mut taken = BTreeSet::new();
    let mut fix = |doc: &mut Value, owner: &str| {
        let mut moved = false;
        resources(doc, owner, None, &mut |s| {
            let slot = confine(dir, &real, s).or_else(|| {
                let path = Path::new(s);
                if dir.join(path).is_file() {
                    return None;
                }
                if path.starts_with(FOREIGN) {
                    Some(s.to_string())
                } else {
                    packed_media(path).then(|| format!("{FOREIGN}/{}", path.file_name().unwrap().to_string_lossy()))
                }
            })?;
            let rel = foreign.entry(location(dir, s)).or_insert_with(|| {
                let name = slot.rsplit('/').next().unwrap_or("文件");
                (1..).map(|n| if n == 1 { slot.clone() } else { format!("{FOREIGN}/{n}/{name}") })
                    .find(|r| !dir.join(r).exists() && taken.insert(crate::export::path_key(r))).unwrap()
            });
            missing.entry(dir.join(&*rel)).or_insert_with(|| s.to_string());
            moved |= rel != s;
            Some(rel.clone())
        });
        packed_resources(doc, owner, &mut |s| {
            if !dir.join(s).is_file() {
                missing.entry(dir.join(s)).or_insert_with(|| s.to_string());
            }
            None
        });
        moved
    };
    if let Some(mut m) = std::fs::read(dir.join("media.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        fix(&mut m, "bin");
        for it in m.as_array_mut().into_iter().flatten() {
            it.as_object_mut().map(|o| o.remove("from"));
            if let Some(path) = it["path"].as_str().map(str::to_string) {
                it["path"] = Value::String(dir.join(path).display().to_string());
            }
        }
        write_atomic(&dir.join("media.json"), &serde_json::to_vec_pretty(&m)?)?;
    }
    for (path, _) in version_files(dir)? {
        let (at, reason, manual, old) = crate::history::load(&path).map_err(|e| CmdError::invalid(format!("包里的历史版本读不了：{e}")))?;
        let mut old = serde_json::to_value(old)?;
        let moved = fix(&mut old, "");
        if attach_fonts(&mut old, &fonts) || moved {
            write_atomic(&path, &serde_json::to_vec(&json!({ "at": at, "reason": reason, "manual": manual, "project": old }))?)?;
        }
    }
    drop_risky(dir)?;
    if let Some(mut map) = std::fs::read(dir.join(SEPARATED)).ok().and_then(|b| serde_json::from_slice::<serde_json::Map<String, Value>>(&b).ok()) {
        map.retain(|_, v| v.as_str().is_some_and(|s| confine(dir, &real, s).is_none()));
        write_atomic(&dir.join(SEPARATED), Value::Object(map).to_string().as_bytes())?;
    }
    fix(&mut doc, "");
    attach_fonts(&mut doc, &fonts);
    let fonts = fonts.into_iter().map(|(family, _)| family).collect::<BTreeSet<_>>();
    yunxin_core::Project::from_json(&doc.to_string()).map_err(|e| CmdError::invalid(format!("包里的草稿读不懂：{}", e.message)))?;
    write_atomic(&dir.join(PROJECT_FILE), &serde_json::to_vec_pretty(&doc)?)?;
    let _ = std::fs::remove_file(&opening);
    Ok((name, missing.into_values().collect(), fonts.into_iter().collect()))
}

pub fn open(app: &App, path: &Path, name: Option<&str>) -> Res<Opened> {
    if !path.is_absolute() || !path.exists() {
        return Err(CmdError::invalid("找不到这个打包的草稿"));
    }
    let _busy = begin()?;
    let (id, dir) = fresh(app)?;
    let got = (|| {
        if path.is_dir() { copy_in(path, &dir, app)? } else { unzip_in(path, &dir, app)? }
        finish(app, &dir, name)
    })();
    match got {
        Ok((name, missing, fonts)) => Ok(Opened { id, name, missing, fonts }),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}
