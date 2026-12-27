
use crate::editor::By;
use crate::error::{CmdError, Res};
use crate::App;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

impl App {
    pub fn export_editor(&self, id: &str, kind: &str, path: Option<&str>) -> Res<Value> {
        self.export_editor_with(id, kind, path, false, false, false)
    }

    pub fn export_editor_with(&self, id: &str, kind: &str, path: Option<&str>, render: bool, collect: bool, masks_ok: bool) -> Res<Value> {
        let out = match path {
            Some(p) if !Path::new(p).is_absolute() => return Err(CmdError::invalid("工程要存的位置要是完整路径")),
            p => p.map(PathBuf::from),
        };
        let dir = self.export_dir();
        let (r, _) = self
            .sessions
            .with(id, By::Ui, |s| {
                let extras = yunxin_engine::nle::Extras { render, collect, masks_ok, ..Default::default() };
                Ok(s.export_editor_options(kind, out, Some(&dir), extras, &yunxin_core::Reporter::silent())?)
            })?;
        Ok(json!({ "file": r.file, "subtitles": r.subtitles, "left_out": r.left_out, "changed": r.changed, "media": r.media }))
    }
}
