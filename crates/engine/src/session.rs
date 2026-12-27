
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use yunxin_core::history::Step;
use yunxin_core::{secs, Editor, Error, ErrorCode, Fps, Id, Op, Project, Result, Source};

pub const FILE: &str = "project.yxproj";
const HISTORY: &str = ".yunxin/history.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default)]
    pub data: Value,
}

impl Reply {
    pub fn new(lines: Vec<String>, data: Value) -> Self {
        Reply { lines, data }
    }
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Config {
    pub speech_dir: Option<PathBuf>,
    pub library_dir: Option<PathBuf>,
    pub words_file: Option<PathBuf>,
    pub ffmpeg_dir: Option<PathBuf>,
    pub face_model: Option<PathBuf>,
    pub face_mesh_model: Option<PathBuf>,
    pub separation_dir: Option<PathBuf>,
    pub matting_model: Option<PathBuf>,
    pub font_dirs: Vec<PathBuf>,
    pub hot_words: Vec<String>,
    pub home: Option<PathBuf>,
    pub proxies: bool,
    pub proxy_size: Option<u32>,
    pub customer: bool,
    pub face_detector: Option<crate::out::FaceSource>,
}

impl Config {
    pub(crate) fn sherpa_bin(&self, name: &str) -> Result<PathBuf> {
        let root = self.speech_dir.as_ref().ok_or_else(|| oops("这台电脑还没装语音识别程序包，人声分离、人脸打码都要用它，先到模型管理里下载"))?;
        Ok(crate::eyes::first_in(&root.join("程序")).join(name))
    }

    pub fn yunet(&self) -> Result<yunxin_vision::face::yunet::YuNet> {
        let model = self.face_model.as_ref().filter(|m| m.is_file()).ok_or_else(|| oops("这台电脑上还没装人脸检测模型，先到模型管理里下载"))?;
        let lib = self.sherpa_bin(if cfg!(target_os = "macos") { "lib/libonnxruntime.dylib" } else { "lib/libonnxruntime.so" })?;
        yunxin_vision::face::yunet::YuNet::new(model, &lib)
    }

    pub fn from_env() -> Config {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let found = |p: PathBuf| p.exists().then_some(p);
        Config {
            speech_dir: env("YUNXIN_SPEECH_DIR").or_else(|| found(dev.join("语音识别"))),
            library_dir: env("YUNXIN_LIBRARY").or_else(|| found(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/library"))),
            words_file: env("YUNXIN_WORDS"),
            ffmpeg_dir: env("YUNXIN_FFMPEG_DIR"),
            face_model: env("YUNXIN_FACE_MODEL"),
            face_mesh_model: env("YUNXIN_FACE_MESH_MODEL"),
            separation_dir: env("YUNXIN_SEPARATION_DIR").or_else(|| found(dev.join("人声分离")).map(|d| crate::eyes::first_in(&d))),
            matting_model: env("YUNXIN_MATTING_MODEL"),
            font_dirs: match std::env::var_os("YUNXIN_FONTS") {
                Some(v) => std::env::split_paths(&v).collect(),
                None => Vec::new(),
            },
            hot_words: std::env::var("YUNXIN_HOT_WORDS").unwrap_or_default().split(',').map(str::trim).filter(|w| !w.is_empty()).map(String::from).collect(),
            home: None,
            proxies: false,
            proxy_size: None,
            customer: true,
            face_detector: None,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    project: Option<Project>,
    #[serde(default)]
    undo: Vec<Step>,
    #[serde(default)]
    redo: Vec<Step>,
    #[serde(default)]
    one_click: Option<usize>,
}

pub struct Change<'a> {
    pub can_undo: bool,
    pub unsaved: bool,
    pub label: &'a str,
    pub ops: &'a [Op],
    pub notes: &'a [String],
    pub created: &'a [Id],
    pub project: &'a Project,
}

pub type OnChange = Box<dyn Fn(&Change) + Send + Sync>;

pub struct Session {
    pub dir: PathBuf,
    pub editor: Editor,
    pub config: Config,
    pub autosave: bool,
    pub(crate) needs_save: AtomicBool,
    pub(crate) detached_history: AtomicBool,
    pub brain: Option<Box<dyn crate::auto::Brain + Send + Sync>>,
    pub on_change: Option<OnChange>,
    pub speaker: Option<Box<dyn crate::speak::Speaker>>,
    pub(crate) one_click: Option<usize>,
    pub(crate) proxy_job: crate::proxy::Job,
}

pub(crate) fn oops(m: impl Into<String>) -> Error {
    Error::invalid(m)
}
pub(crate) fn io_err(what: impl std::fmt::Display, e: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::Io, format!("{what}：{e}"))
}
pub(crate) fn media_err(e: yunxin_media::MediaError) -> Error {
    match e {
        yunxin_media::MediaError::Cancelled => Error::new(ErrorCode::Cancelled, "已取消"),
        e => Error::new(ErrorCode::Io, e.to_string()),
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| io_err(format!("建不了 {}", d.display()), e))?;
    }
    let name = path.file_name().map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
    let (tmp, mut f) = loop {
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
        match std::fs::File::create_new(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io_err(format!("存不了 {}", path.display()), e)),
        }
    };
    let written = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    written.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io_err(format!("存不了 {}", path.display()), e)
    })
}

struct TempCopy(PathBuf);

impl TempCopy {
    fn reserve(assets: &Path) -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        loop {
            let dir = assets.join(format!(".import-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir.join("part"))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        if std::fs::remove_file(&self.0).is_err() && strip_acl(&self.0) {
            let _ = std::fs::remove_file(&self.0);
        }
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

#[cfg(target_os = "macos")]
fn strip_acl(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file()) && std::process::Command::new("/bin/chmod").arg("-N").arg(path).output().is_ok_and(|out| out.status.success())
}

#[cfg(not(target_os = "macos"))]
fn strip_acl(_: &Path) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn locked(src: &Path) -> std::io::Result<bool> {
    const UF_IMMUTABLE: u32 = 0x2;
    const UF_APPEND: u32 = 0x4;
    const SF_IMMUTABLE: u32 = 0x20000;
    const SF_APPEND: u32 = 0x40000;
    Ok(std::os::macos::fs::MetadataExt::st_flags(&std::fs::metadata(src)?) & (UF_IMMUTABLE | UF_APPEND | SF_IMMUTABLE | SF_APPEND) != 0)
}

#[cfg(not(target_os = "macos"))]
fn locked(_: &Path) -> std::io::Result<bool> {
    Ok(false)
}

#[cfg(unix)]
fn other_volume(src: &Path, dir: &Path) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(std::fs::metadata(src)?.dev() != std::fs::metadata(dir)?.dev())
}

#[cfg(not(unix))]
fn other_volume(_: &Path, _: &Path) -> std::io::Result<bool> {
    Ok(false)
}

fn place_copy<'a>(src: &Path, temp: &'a Path, dest: &'a Path, copied: &mut bool, link: impl FnOnce(&'a Path, &'a Path) -> std::io::Result<()>) -> std::io::Result<()> {
    if !*copied {
        if temp.symlink_metadata().is_ok() {
            return Err(std::io::Error::other("临时文件名已被占用"));
        }
        if locked(src)? || other_volume(src, temp.parent().unwrap_or(temp))? {
            let mut output = std::fs::File::create_new(temp).map_err(std::io::Error::other)?;
            let mut input = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(src)?);
            std::io::copy(&mut input, &mut output)?;
            output.sync_all()?;
            if let Ok(time) = input.get_ref().metadata().and_then(|m| m.modified()) {
                let _ = output.set_modified(time);
            }
        } else {
            std::fs::copy(src, temp)?;
            if cfg!(unix) {
                std::fs::File::open(temp)?.sync_all()?;
            }
        }
        *copied = true;
    }
    match link(temp, dest) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            std::fs::File::create_new(dest)?;
            std::fs::rename(temp, dest).or_else(|failed| if strip_acl(temp) { std::fs::rename(temp, dest) } else { Err(failed) }).inspect_err(|_| {
                let _ = std::fs::remove_file(dest);
            })?;
            *copied = false;
            Ok(())
        }
        linked => linked,
    }
}

fn same_contents(a: &Path, b: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut left, mut right) = ([0; 65536], [0; 65536]);
    loop {
        let n = a.read(&mut left)?;
        if n == 0 {
            return Ok(b.read(&mut right)? == 0);
        }
        b.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
    }
}

impl Session {
    pub fn create(dir: &Path, name: &str, config: Config) -> Result<Session> {
        if dir.join(FILE).exists() {
            return Err(oops(format!("{} 里已经有草稿了，用打开", dir.display())));
        }
        std::fs::create_dir_all(dir.join("assets")).map_err(|e| io_err(format!("建不了 {}", dir.display()), e))?;
        let s = Self::blank(dir, name, config);
        s.save()?;
        Ok(s)
    }

    pub fn blank(dir: &Path, name: &str, config: Config) -> Session {
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.name = if name.is_empty() { dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { name.into() };
        Session { dir: dir.to_path_buf(), editor: Editor::new(p), config, autosave: true, needs_save: AtomicBool::new(false), detached_history: AtomicBool::new(false), brain: None, on_change: None, speaker: None, one_click: None, proxy_job: Default::default() }
    }

    pub fn open(dir: &Path, config: Config) -> Result<Session> {
        let p = Project::load(dir.join(FILE))?;
        let file = dir.join(HISTORY);
        let saved = std::fs::read(&file).ok()
            .and_then(|s| yunxin_core::io::read_json::<Saved>(s).ok())
            .filter(|s| s.project.as_ref() == Some(&p));
        let detached_history = AtomicBool::new(saved.is_none() && file.symlink_metadata().is_ok());
        let saved = saved.unwrap_or_default();
        let mut editor = Editor::with_history(p, saved.undo, saved.redo);
        editor.trim_history();
        Ok(Session { dir: dir.to_path_buf(), editor, config, autosave: true, needs_save: AtomicBool::new(false), detached_history, brain: None, on_change: None, speaker: None, one_click: saved.one_click, proxy_job: Default::default() })
    }

    pub fn detached_history(&self) -> bool {
        self.detached_history.load(Ordering::Relaxed)
    }

    fn preserve_history(&self) -> std::io::Result<()> {
        use std::io::Write;
        let history = self.dir.join(HISTORY);
        let backups = self.dir.join(".yunxin/history-backups");
        if history.is_symlink() || self.dir.join(".yunxin").is_symlink() || backups.is_symlink() {
            return Err(std::io::Error::other("撤销记录不能是符号链接"));
        }
        let bytes = std::fs::read(history)?;
        std::fs::create_dir_all(&backups)?;
        let mut n = 0u64;
        loop {
            n += 1;
            let path = backups.join(format!("history-{n}.bak"));
            let mut file = match std::fs::File::create_new(&path) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            let result = file.write_all(&bytes).and_then(|_| file.sync_all());
            drop(file);
            if result.is_err() {
                let _ = std::fs::remove_file(path);
            }
            return result;
        }
    }

    pub fn needs_save(&self) -> bool {
        self.needs_save.load(Ordering::Relaxed)
    }

    pub fn save(&self) -> Result<()> {
        let result = self.project().save(self.dir.join(FILE));
        self.needs_save.store(result.is_err(), Ordering::Relaxed);
        result.map_err(|e| e.context("草稿未保存，请检查存储位置后重试。"))?;
        if self.detached_history() {
            self.preserve_history().map_err(|e| io_err("草稿已保存，旧撤销记录无法备份，未覆盖原件", e))?;
            self.detached_history.store(false, Ordering::Relaxed);
        }
        let (undo, redo) = self.editor.history();
        let one_click = self.one_click.and_then(|m| m.checked_sub(self.editor.history_position() - undo.len()));
        let saved = serde_json::json!({ "project": self.project(), "undo": undo, "redo": redo, "one_click": one_click });
        write_atomic(&self.dir.join(HISTORY), saved.to_string().as_bytes())
            .map_err(|e| e.context("草稿已保存，撤销记录未保存。"))
    }

    pub(crate) fn autosave(&self) -> Result<()> {
        if self.autosave {
            self.save()
        } else {
            self.needs_save.store(true, Ordering::Relaxed);
            Ok(())
        }
    }

    pub fn project(&self) -> &Project {
        &self.editor.project
    }

    pub fn apply(&mut self, ops: &[Op], label: &str) -> Result<Vec<Id>> {
        self.apply_noted(ops, &[], label)
    }

    pub fn apply_noted(&mut self, ops: &[Op], notes: &[String], label: &str) -> Result<Vec<Id>> {
        let before = self.editor.push_count();
        let position = self.editor.history_position();
        let branching = self.editor.can_redo();
        let ids = self.editor.apply(ops, label)?;
        if branching && self.editor.push_count() != before {
            self.one_click = self.one_click.filter(|&m| m < position);
        }
        let saved = self.autosave();
        if self.editor.push_count() == before {
            return saved.map(|_| ids);
        }
        let notes: Vec<String> = (0..ops.len()).map(|i| notes.get(i).cloned().unwrap_or_default()).collect();
        self.tell(label, ops, &notes, &ids);
        saved.map(|_| ids)
    }

    pub(crate) fn tell(&self, label: &str, ops: &[Op], notes: &[String], created: &[Id]) {
        if let Some(f) = &self.on_change {
            f(&Change { label, ops, notes, created, project: &self.editor.project, unsaved: self.needs_save(), can_undo: self.editor.can_undo() });
        }
    }

    pub fn undo(&mut self) -> Result<Option<String>> {
        let r = self.editor.undo()?;
        let saved = self.autosave();
        if let Some(l) = &r {
            self.tell(&format!("撤销 {l}"), &[], &[], &[]);
        }
        saved.map(|_| r)
    }

    pub fn redo(&mut self) -> Result<Option<String>> {
        let r = self.editor.redo()?;
        let saved = self.autosave();
        if let Some(l) = &r {
            self.tell(&format!("重做 {l}"), &[], &[], &[]);
        }
        saved.map(|_| r)
    }

    pub fn undo_one_click(&mut self) -> Result<usize> {
        let mark = self.one_click.ok_or_else(|| oops("没有可以撤回的一键成片"))?;
        let n = self.editor.history_position().saturating_sub(mark);
        if n == 0 || n > self.editor.depth() {
            return Err(oops("一键成片之前的撤销记录已经没了，撤不回去"));
        }
        let mut editor = self.editor.clone();
        for _ in 0..n {
            editor.undo()?;
        }
        self.editor = editor;
        self.one_click = None;
        let saved = self.autosave();
        self.tell("撤回一键成片", &[], &[], &[]);
        saved.map(|_| n)
    }

    pub fn abs(&self, rel: &str) -> PathBuf {
        self.dir.join(rel)
    }

    pub fn tools(&self) -> Result<yunxin_media::Tools> {
        yunxin_media::Tools::locate(self.config.ffmpeg_dir.as_deref()).map_err(|_| oops("找不到 ffmpeg，软件装得不完整"))
    }

    pub fn probe(&self, rel: &str) -> Result<yunxin_media::MediaInfo> {
        yunxin_media::probe(&self.tools()?, &self.abs(rel)).map_err(media_err)
    }

    pub fn source_of(&self, rel: &str) -> Result<Source> {
        let m = self.probe(rel)?;
        let duration = Some(secs(m.duration)).filter(|d| *d > 0);
        Ok(match m.kind {
            yunxin_media::MediaKind::Video => Source::Video { path: rel.into(), duration },
            yunxin_media::MediaKind::Audio => Source::Audio { path: rel.into(), duration, stream: None },
            yunxin_media::MediaKind::Image => Source::Image { path: rel.into() },
        })
    }

    pub fn import(&mut self, files: &[PathBuf], copy: bool) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for f in files {
            let meta = std::fs::metadata(f).map_err(|_| oops(format!("文件不存在：{}", f.display())))?;
            if !meta.is_file() {
                return Err(oops(format!("不是文件：{}", f.display())));
            }
            let rel = if copy {
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "素材".into());
                let (stem, ext) = match name.rsplit_once('.') {
                    Some((s, e)) => (s.to_string(), format!(".{e}")),
                    None => (name.clone(), String::new()),
                };
                let assets = self.dir.join("assets");
                if self.dir.is_symlink() || assets.is_symlink() {
                    return Err(oops("草稿或素材目录不能是符号链接"));
                }
                std::fs::create_dir_all(&assets).map_err(|e| io_err("建不了 assets", e))?;
                let mut temp = None;
                let mut copied = false;
                let mut n = 1;
                loop {
                    let rel = if n == 1 { format!("assets/{name}") } else { format!("assets/{stem}-{n}{ext}") };
                    let dest = self.abs(&rel);
                    if dest.symlink_metadata().is_err() {
                        if temp.is_none() {
                            temp = Some(TempCopy::reserve(&assets).map_err(|e| io_err("建不了素材临时目录", e))?);
                        }
                        match place_copy(f, &temp.as_ref().unwrap().0, &dest, &mut copied, std::fs::hard_link) {
                            Ok(()) => break rel,
                            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                            Err(e) => return Err(io_err(format!("拷不了 {}", f.display()), e)),
                        }
                    }
                    if dest.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() == meta.len()) && same_contents(f, &dest).unwrap_or(false) {
                        break rel;
                    }
                    n += 1;
                }
            } else {
                relative(&self.dir, f)?
            };
            self.probe(&rel).map_err(|e| oops(format!("{} 打不开：{e}", f.display())))?;
            out.push(rel);
        }
        if self.config.proxies {
            self.proxies_later(&out);
        }
        Ok(out)
    }

    pub fn place_videos(&mut self, rels: &[String]) -> Result<usize> {
        let p = self.project();
        let on = |rel: &str| p.tracks.iter().flat_map(|t| &t.clips).any(|c| c.source.path() == Some(rel));
        let add: Vec<&String> = rels.iter().filter(|r| !on(r)).collect();
        if add.is_empty() {
            return Ok(0);
        }
        let main = yunxin_core::main_index(p).ok_or_else(|| oops("草稿里没有主轨"))?;
        let mut ops = Vec::new();
        if p.tracks.iter().all(|t| t.clips.is_empty()) {
            let v = self.probe(add[0])?.video.ok_or_else(|| oops(format!("{} 不是视频", add[0])))?;
            let (w, h) = v.display_size();
            let (sw, sh) = if h > w { (1080, 1920) } else { (1920, 1080) };
            ops.push(Op::SetProject { path: "/stage/width".into(), value: sw.into() });
            ops.push(Op::SetProject { path: "/stage/height".into(), value: sh.into() });
        }
        let track = p.tracks[main].id.clone();
        let mut at = p.tracks[main].clips.iter().map(|c| c.end()).max().unwrap_or(0);
        for rel in &add {
            let source = self.source_of(rel)?;
            let len = source.duration().ok_or_else(|| oops(format!("{rel} 看不出多长")))?;
            ops.push(Op::AddClip { track: track.clone(), clip: yunxin_core::Clip::new(Id::default(), source, at, 0, len) });
            at += len;
        }
        self.apply(&ops, "放上时间线")?;
        Ok(add.len())
    }

    pub fn fonts(&self) -> yunxin_render_text::FontLib {
        let mut f = yunxin_render_text::FontLib::new();
        f.load_system();
        for d in &self.config.font_dirs {
            f.load_dir(d, true);
        }
        f
    }

    pub fn brief(&self) -> String {
        yunxin_core::brief(self.project())
    }
}

pub(crate) fn relative(dir: &Path, to: &Path) -> Result<String> {
    let canon = |p: &Path| p.canonicalize().map_err(|e| io_err(format!("找不到 {}", p.display()), e));
    let (a, b) = (canon(dir)?, canon(to)?);
    let (a, b): (Vec<Component>, Vec<Component>) = (a.components().collect(), b.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".into(); a.len() - same];
    parts.extend(b[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename(n: usize) -> Op {
        Op::SetProject { path: "/name".into(), value: n.to_string().into() }
    }

    #[test]
    fn reopening_after_history_write_failed_discards_stale_undo_and_redo() {
        let dir = std::env::temp_dir().join(format!("yx-eng-history-mismatch-{}", std::process::id()));
        let mut s = Session::create(&dir, "原稿", Config::default()).unwrap();
        s.apply(&[rename(1)], "时间线改名").unwrap();
        s.one_click = Some(0);
        s.apply(&[rename(2)], "时间线改名").unwrap();
        s.undo().unwrap();
        let intact = Session::open(&dir, Config::default()).unwrap();
        assert!(intact.editor.can_undo() && intact.editor.can_redo());
        let history = dir.join(".yunxin");
        let previous = dir.join("previous");
        std::fs::rename(&history, &previous).unwrap();
        std::fs::write(&history, b"blocked").unwrap();
        let err = s.apply(&[rename(3)], "时间线改名").unwrap_err();
        assert!(err.message.contains("草稿已保存"));
        assert!(!s.needs_save());
        std::fs::remove_file(&history).unwrap();
        std::fs::rename(previous, history).unwrap();
        let mut reopened = Session::open(&dir, Config::default()).unwrap();
        assert_eq!(reopened.project().name, "3");
        assert!(!reopened.editor.can_undo() && !reopened.editor.can_redo());
        assert!(reopened.undo_one_click().is_err());
        assert!(reopened.detached_history());
        let stale = std::fs::read(dir.join(HISTORY)).unwrap();
        reopened.apply(&[rename(4)], "时间线改名").unwrap();
        assert_eq!(std::fs::read(dir.join(".yunxin/history-backups/history-1.bak")).unwrap(), stale);
        assert!(!reopened.detached_history());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_history_is_retained_before_following_edits_can_replace_it() {
        let dir = std::env::temp_dir().join(format!("yx-eng-history-legacy-{}", std::process::id()));
        let mut s = Session::create(&dir, "原稿", Config::default()).unwrap();
        s.apply(&[rename(1)], "时间线改名").unwrap();
        let file = dir.join(HISTORY);
        let mut legacy: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        legacy.as_object_mut().unwrap().remove("project");
        let raw = serde_json::to_vec_pretty(&legacy).unwrap();
        std::fs::write(&file, &raw).unwrap();
        let mut reopened = Session::open(&dir, Config::default()).unwrap();
        assert!(reopened.detached_history() && !reopened.editor.can_undo());
        assert_eq!(std::fs::read(&file).unwrap(), raw);
        let backups = dir.join(".yunxin/history-backups");
        std::fs::write(&backups, b"blocked").unwrap();
        assert!(reopened.apply(&[rename(2)], "时间线改名").is_err());
        assert!(reopened.detached_history());
        assert_eq!(std::fs::read(&file).unwrap(), raw);
        assert_eq!(Project::load(dir.join(FILE)).unwrap().name, "2");
        std::fs::remove_file(&backups).unwrap();
        std::fs::create_dir(&backups).unwrap();
        std::fs::write(backups.join("history-1.bak"), b"keep").unwrap();
        reopened.save().unwrap();
        assert_eq!(std::fs::read(backups.join("history-1.bak")).unwrap(), b"keep");
        assert_eq!(std::fs::read(backups.join("history-2.bak")).unwrap(), raw);
        let mut next = Session::open(&dir, Config::default()).unwrap();
        assert!(!next.detached_history());
        assert_eq!(next.editor.depth(), 1);
        next.undo().unwrap();
        assert_eq!(next.project().name, "1");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_click_never_reports_zero_or_restores_a_truncated_sequence() {
        let mut s = Session::blank(Path::new("."), "原稿", Config::default());
        s.autosave = false;
        s.editor.limit = 2;
        s.one_click = Some(0);
        assert!(s.undo_one_click().is_err());
        for n in 1..=3 {
            s.apply(&[rename(n)], "时间线改名").unwrap();
        }
        assert_eq!((s.editor.depth(), s.editor.history_position()), (2, 3));
        let before = s.editor.clone();
        assert!(s.undo_one_click().is_err());
        assert_eq!(s.project(), &before.project);
        assert_eq!(s.editor.history(), before.history());
        s.one_click = Some(1);
        assert_eq!(s.undo_one_click().unwrap(), 2);
        assert_eq!(s.project().name, "1");
        assert!(s.undo_one_click().is_err());
    }

    #[test]
    fn failing_inverse_leaves_the_entire_one_click_sequence_intact() {
        let mut s = Session::blank(Path::new("."), "原稿", Config::default());
        s.autosave = false;
        let bad = Step { label: "损坏".into(), ops: vec![Op::SetProject { path: "/invalid".into(), value: 0.into() }] };
        s.editor = Editor::with_history(s.project().clone(), vec![bad], Vec::new());
        s.one_click = Some(0);
        s.apply(&[rename(1)], "时间线改名").unwrap();
        let before = s.editor.clone();
        assert!(s.undo_one_click().is_err());
        assert_eq!(s.project(), &before.project);
        assert_eq!(s.editor.history(), before.history());
        assert_eq!(s.one_click, Some(0));
    }

    #[test]
    fn temp_copy_skips_existing_paths_and_cleans_its_private_directory() {
        let base = std::env::temp_dir().join(format!("yx-eng-import-owner-{}", std::process::id()));
        std::fs::create_dir(&base).unwrap();
        let taken = base.join(format!(".import-{}-0", std::process::id()));
        std::fs::write(&taken, b"keep").unwrap();
        let temp = TempCopy::reserve(&base).unwrap();
        let private = temp.0.parent().unwrap().to_owned();
        assert_ne!(private, taken);
        std::fs::write(&temp.0, b"partial").unwrap();
        drop(temp);
        assert!(!private.exists());
        assert_eq!(std::fs::read(taken).unwrap(), b"keep");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn relative_paths() {
        let base = std::env::temp_dir().join(format!("yx-eng-rel-{}", std::process::id()));
        std::fs::create_dir_all(base.join("a/b")).unwrap();
        std::fs::create_dir_all(base.join("c")).unwrap();
        std::fs::write(base.join("c/x.mp4"), b"1").unwrap();
        assert_eq!(relative(&base.join("a/b"), &base.join("c/x.mp4")).unwrap(), "../../c/x.mp4");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn write_atomic_leaves_no_temp_and_keeps_old_on_failure() {
        let base = std::env::temp_dir().join(format!("yx-eng-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let f = base.join("sub/a.json");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        let left: Vec<String> = std::fs::read_dir(base.join("sub")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["a.json".to_string()], "不留临时文件");
        let d = base.join("sub/dir");
        std::fs::create_dir_all(d.join("x")).unwrap();
        assert!(write_atomic(&d, b"x").is_err());
        assert!(d.join("x").is_dir());
        assert!(!std::fs::read_dir(base.join("sub")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn place_copy_moves_the_temp_copy_when_hard_links_are_unsupported() {
        let base = std::env::temp_dir().join(format!("yx-eng-place-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (src, temp, dest) = (base.join("src"), base.join(".import-0"), base.join("dest"));
        std::fs::write(&src, b"bytes").unwrap();
        let mut copied = false;
        place_copy(&src, &temp, &dest, &mut copied, |_, _| {
            std::fs::write(&src, b"")?;
            Err(std::io::ErrorKind::Unsupported.into())
        })
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"bytes");
        assert!(!temp.exists() && !copied);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn place_copy_keeps_an_existing_file_and_the_temp_copy_when_hard_links_are_unsupported() {
        let base = std::env::temp_dir().join(format!("yx-eng-place-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (src, temp, dest) = (base.join("src"), base.join(".import-0"), base.join("dest"));
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(&dest, b"old").unwrap();
        let mut copied = false;
        let err = place_copy(&src, &temp, &dest, &mut copied, |_, _| Err(std::io::ErrorKind::Unsupported.into())).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&dest).unwrap(), b"old");
        assert_eq!(std::fs::read(&temp).unwrap(), b"new");
        assert!(copied);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn other_volume_is_true_across_devices_and_false_within_one() {
        let base = std::env::temp_dir().join(format!("yx-eng-volume-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("src"), b"bytes").unwrap();
        let (across, within) = (other_volume(Path::new("/dev/null"), &std::env::temp_dir()), other_volume(&base.join("src"), &base));
        std::fs::remove_dir_all(&base).unwrap();
        assert!(across.unwrap());
        assert!(!within.unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn place_copy_fails_without_reporting_a_name_clash_when_the_temp_name_is_taken() {
        let base = std::env::temp_dir().join(format!("yx-eng-place-taken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (temp, dest) = (base.join(".import-0"), base.join("dest"));
        std::fs::create_dir_all(&temp).unwrap();
        let mut copied = false;
        let kind = place_copy(Path::new("/dev/null"), &temp, &dest, &mut copied, |_, _| Ok(())).map_err(|e| e.kind());
        std::fs::remove_dir_all(&base).unwrap();
        assert!(kind.is_err_and(|k| k != std::io::ErrorKind::AlreadyExists), "{kind:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn place_copy_moves_a_copy_that_took_a_no_delete_rule_when_hard_links_are_unsupported() {
        use std::process::Command;
        let base = std::env::temp_dir().join(format!("yx-eng-place-rule-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (src, temp, dest) = (base.join("src"), base.join(".import-0"), base.join("dest"));
        std::fs::write(&src, b"bytes").unwrap();
        let mut copied = false;
        let placed = place_copy(&src, &temp, &dest, &mut copied, |copy, _| {
            let denied = Command::new("chmod").args(["+a", "everyone deny delete"]).arg(copy).output().is_ok_and(|out| out.status.success());
            Err(if denied { std::io::ErrorKind::Unsupported } else { std::io::ErrorKind::AlreadyExists }.into())
        });
        let read = std::fs::read(&dest);
        let left = temp.symlink_metadata().is_ok();
        let removed = std::fs::remove_file(&dest);
        let allowed = Command::new("chmod").args(["-R", "-N"]).arg(&base).output().is_ok_and(|out| out.status.success());
        let cleared = std::fs::remove_dir_all(&base);
        assert!(allowed);
        cleared.unwrap();
        placed.unwrap();
        assert_eq!(read.unwrap(), b"bytes");
        assert!(!left && !copied);
        removed.unwrap();
    }
}

#[cfg(test)]
mod props_core_ops {
    use super::write_atomic;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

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
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    fn temps(d: &Path) -> Vec<String> {
        std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".tmp")).collect()
    }

    fn base(name: &str) -> std::path::PathBuf {
        let b = std::env::temp_dir().join(format!("yx-eng-props-core-ops-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        b
    }

    #[test]
    fn any_bytes_to_any_name_read_back_exactly_and_leave_no_temp() {
        let root = base("names");
        let names = ["a.json", "草稿 1.yxproj", "🎬.bin", ".hidden", "no_ext", "v1.2.3.txt", "  空格  ", "长长长长长长长长长长长长长长长长长长长长.json"];
        let mut r = Rng(0xB121_E9);
        for seed in 0..160u64 {
            let dir = root.join(format!("d{}", seed % 5)).join(if seed % 3 == 0 { "新/一层" } else { "." });
            let name = names[(seed as usize) % names.len()];
            let len = match r.below(5) {
                0 => 0,
                1 => 1,
                2 => r.below(100) as usize,
                3 => r.below(70_000) as usize,
                _ => 2_000_000 + r.below(1000) as usize,
            };
            let bytes: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
            let f = dir.join(name);
            write_atomic(&f, &bytes).unwrap_or_else(|e| panic!("种子 {seed}：{name:?} 写不了：{e}"));
            assert!(std::fs::read(&f).unwrap() == bytes, "种子 {seed}：{name:?} 读回来不一样");
            assert!(temps(&dir).is_empty(), "种子 {seed}：留了临时文件 {:?}", temps(&dir));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn failed_writes_keep_the_old_file_and_leave_no_temp() {
        use std::os::unix::fs::PermissionsExt;
        let root = base("fail");
        let mut r = Rng(0xB121_FA);
        for seed in 0..40u64 {
            let old: Vec<u8> = (0..r.below(5_000)).map(|_| r.next() as u8).collect();
            let new: Vec<u8> = (0..r.below(5_000) + 1).map(|_| r.next() as u8).collect();
            let d = root.join(format!("dir{seed}"));
            std::fs::create_dir_all(d.join("x")).unwrap();
            assert!(write_atomic(&d, &new).is_err(), "种子 {seed}");
            assert!(d.join("x").is_dir() && temps(&root).is_empty(), "种子 {seed}：{:?}", temps(&root));
            let ro = root.join(format!("ro{seed}"));
            std::fs::create_dir_all(&ro).unwrap();
            let f = ro.join("a.json");
            write_atomic(&f, &old).unwrap();
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
            let res = write_atomic(&f, &new);
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(res.is_err(), "种子 {seed}：只读文件夹照样写进去了");
            assert!(std::fs::read(&f).unwrap() == old && temps(&ro).is_empty(), "种子 {seed}：旧文件被动了或留了临时文件");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn concurrent_writers_never_expose_half_a_file() {
        let root = base("race");
        std::fs::create_dir_all(&root).unwrap();
        let f = root.join("a.json");
        let payloads: Vec<Vec<u8>> = (0..4u8).map(|k| vec![b'a' + k; 300_000 + k as usize * 7]).collect();
        write_atomic(&f, &payloads[0]).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let torn = Arc::new(AtomicUsize::new(0));
        let reader = {
            let (f, stop, torn, payloads) = (f.clone(), stop.clone(), torn.clone(), payloads.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(b) = std::fs::read(&f) {
                        if !payloads.contains(&b) {
                            torn.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            })
        };
        let writers: Vec<_> = payloads
            .iter()
            .cloned()
            .map(|p| {
                let f = f.clone();
                std::thread::spawn(move || (0..40).filter(|_| write_atomic(&f, &p).is_err()).count())
            })
            .collect();
        let failed: usize = writers.into_iter().map(|w| w.join().unwrap()).sum();
        stop.store(true, Ordering::Relaxed);
        reader.join().unwrap();
        assert_eq!(failed, 0, "并发写有失败的");
        assert_eq!(torn.load(Ordering::Relaxed), 0, "读到了半截内容");
        assert!(payloads.contains(&std::fs::read(&f).unwrap()));
        assert!(temps(&root).is_empty(), "留了临时文件 {:?}", temps(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
