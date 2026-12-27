
use crate::error::{Error, ErrorCode, Result};
use crate::model::*;
use crate::time::Fps;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::Path;

const MAX_DEPTH: usize = 256;

pub(crate) fn with_stack<T: Send>(depth: usize, f: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    if depth <= 24 {
        return f();
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new().stack_size(32 << 20).spawn_scoped(scope, f)
            .map_err(|e| Error::new(ErrorCode::Io, format!("无法处理多层草稿：{e}")))?
            .join().map_err(|_| Error::invalid("处理多层草稿失败"))?
    })
}

pub(crate) fn value_depth(v: &Value, depth: usize) -> Result<usize> {
    if depth > MAX_DEPTH {
        return Err(Error::invalid("数据嵌套太深"));
    }
    let visit = |max: usize, x: &Value| Ok(max.max(value_depth(x, depth + 1)?));
    match v {
        Value::Array(a) => a.iter().try_fold(depth, visit),
        Value::Object(m) => m.values().try_fold(depth, visit),
        _ => Ok(depth),
    }
}

pub(crate) fn check_depth(p: &Project) -> Result<()> {
    fn check(source: &Source, depth: usize) -> Result<()> {
        match source {
            Source::Compound { tracks } => {
                if depth >= 45 {
                    return Err(Error::invalid("复合片段最多嵌套 45 层"));
                }
                for c in tracks.iter().flat_map(|t| &t.clips) {
                    check(&c.source, depth + 1)?;
                }
            }
            Source::Template { params, .. } => { value_depth(params, 16 + 5 * depth)?; }
            _ => {}
        }
        Ok(())
    }
    let bodies = p.timelines.iter().filter_map(|t| t.body.as_ref()).map(|b| (&b.tracks, &b.cover));
    for (tracks, cover) in std::iter::once((&p.tracks, &p.cover)).chain(bodies) {
        for c in tracks.iter().flat_map(|t| &t.clips) {
            check(&c.source, 0)?;
        }
        for layer in cover.iter().flat_map(|c| &c.designs).flat_map(|d| &d.layers) {
            if let Some(source) = &layer.source {
                check(source, 0)?;
            }
        }
    }
    Ok(())
}

pub fn read_json<T: DeserializeOwned + Send>(data: impl AsRef<[u8]>) -> Result<T> {
    let (mut depth, mut max, mut quoted) = (0usize, 0, false);
    let data = data.as_ref();
    let mut bytes = data.iter().copied();
    while let Some(b) = bytes.next() {
        match b {
            b'\\' if quoted => { bytes.next(); }
            b'"' => quoted = !quoted,
            b'[' | b'{' if !quoted => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(Error::new(ErrorCode::Parse, "草稿嵌套太深"));
                }
                max = max.max(depth);
            }
            b']' | b'}' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    with_stack(max, || {
        let mut de = serde_json::Deserializer::from_slice(data);
        if max >= 128 {
            de.disable_recursion_limit();
        }
        T::deserialize(&mut de).and_then(|v| de.end().map(|_| v))
            .map_err(|e| Error::new(ErrorCode::Parse, format!("草稿文件坏了：{e}")))
    })
}

impl Project {
    pub fn new(width: u32, height: u32, fps: Fps) -> Project {
        let mut main = Track::new(Id("t1".into()), TrackKind::Video);
        main.main = true;
        Project {
            version: SCHEMA_VERSION,
            name: String::new(),
            stage: Stage { width, height, fps, ..Default::default() },
            settings: EditSettings::default(),
            tracks: vec![main],
            markers: Vec::new(),
            cover: None,
            meta: Default::default(),
            next_id: 1,
            timelines: Vec::new(),
            fonts: Vec::new(),
        }
    }

    pub fn from_json(s: &str) -> Result<Project> {
        Self::from_value(read_json(s)?)
    }

    pub fn from_value(v: Value) -> Result<Project> {
        let depth = value_depth(&v, 0)?;
        with_stack(depth, || Self::decode(v))
    }

    fn decode(v: Value) -> Result<Project> {
        let ver = v.get("version").and_then(|x| x.as_u64()).unwrap_or(0);
        if ver == 0 {
            return Err(Error::new(ErrorCode::Parse, "这不是SpicaCut的草稿（缺 version）"));
        }
        if ver > u64::from(SCHEMA_VERSION) {
            return Err(Error::new(ErrorCode::Version, format!("这个草稿是新版软件存的（格式 {ver}，本机只认到 {SCHEMA_VERSION}），请升级SpicaCut")));
        }
        let mut p: Project = serde_json::from_value(v).map_err(|e| Error::new(ErrorCode::Parse, format!("草稿内容不对：{e}")))?;
        p.repair_styles();
        crate::edit::validate(&p)?;
        Ok(p)
    }

    fn repair_styles(&mut self) {
        crate::edit::repair_styles(&mut self.tracks);
        for body in self.timelines.iter_mut().filter_map(|t| t.body.as_mut()) {
            crate::edit::repair_styles(&mut body.tracks);
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Project> {
        let path = path.as_ref();
        let s = std::fs::read_to_string(path).map_err(|e| Error::new(ErrorCode::Io, format!("读不了 {}：{e}", path.display())))?;
        Project::from_json(&s)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        crate::edit::validate(self)?;
        let path = path.as_ref();
        let io = |e: std::io::Error| Error::new(ErrorCode::Io, format!("存不了 {}：{e}", path.display()));
        let (tmp, f) = loop {
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = path.with_file_name(format!(".yxproj.{}.{seq}.tmp", std::process::id()));
            if tmp == path {
                continue;
            }
            match std::fs::File::create_new(&tmp) {
                Ok(f) => break (tmp, f),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io(e)),
            }
        };
        let write = (|| -> std::io::Result<()> {
            let mut writer = std::io::BufWriter::new(f);
            serde_json::to_writer_pretty(&mut writer, self)?;
            writer.flush()?;
            writer.get_ref().sync_all()?;
            drop(writer);
            std::fs::rename(&tmp, path)
        })();
        if let Err(e) = write {
            let _ = std::fs::remove_file(&tmp);
            return Err(io(e));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply, Op};

    #[test]
    fn deep_compound_edit_and_reopen_are_bounded() {
        let mut p = Project::new(640, 480, Fps::new(30, 1));
        p.name = "\\\"[{}]".repeat(300);
        p.tracks[0].clips.push(Clip::new("c".into(), Source::Image { path: "a.png".into() }, 0, 0, 1_000_000));
        for _ in 0..45 {
            let op = Op::MakeCompound { clips: vec![p.tracks[0].clips[0].id.clone()], id: None };
            p = apply(&p, &[op]).unwrap().project;
        }
        let clip = p.tracks[0].clips[0].id.clone();
        let path = format!("{}/name", "/source/tracks/0/clips/0".repeat(45));
        let set = Op::Set { clip: clip.clone(), path, value: Value::from("标题") };
        p = apply(&p, &[set]).unwrap().project;
        assert_eq!(Project::from_json(&p.to_json()).unwrap(), p);
        assert!(apply(&p, &[Op::MakeCompound { clips: vec![clip.clone()], id: None }]).is_err());
        assert!(apply(&p, &[Op::Set { clip, path: "/x".repeat(4096), value: Value::Null }]).is_err());
        assert!(Project::from_json(&"[".repeat(4096)).is_err());
        assert!(Project::from_json(&(p.to_json() + "[]")).is_err());
    }
}
