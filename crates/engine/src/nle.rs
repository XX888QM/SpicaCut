
use crate::session::{Reply, Session};
use serde_json::json;
use std::path::{Path, PathBuf};
use yunxin_core::{Error, Reporter, Result};
pub use yunxin_interchange::Extras;
use yunxin_interchange::{Format, Report};

pub(crate) fn feature_format(name: &str) -> Option<&'static str> {
    match name {
        "export-premiere" => Some("premiere"),
        "export-fcpxml" => Some("fcpxml"),
        "export-otio" => Some("otio"),
        _ => None,
    }
}

fn format_of(kind: &str) -> Result<Format> {
    Format::parse(kind).ok_or_else(|| Error::invalid(format!("不认识的工程格式：{kind}（premiere、fcpxml 或 otio）")))
}

impl Session {
    pub fn export_editor(&self, kind: &str, out: Option<PathBuf>, into: Option<&Path>) -> Result<Report> {
        self.export_editor_with(kind, out, into, false, false, &Reporter::silent())
    }

    pub fn export_editor_with(&self, kind: &str, out: Option<PathBuf>, into: Option<&Path>, render: bool, collect: bool, r: &Reporter) -> Result<Report> {
        self.export_editor_options(kind, out, into, Extras { render, collect, ..Default::default() }, r)
    }

    pub fn export_editor_options(&self, kind: &str, out: Option<PathBuf>, into: Option<&Path>, mut extras: Extras, r: &Reporter) -> Result<Report> {
        let format = format_of(kind)?;
        let p = self.project();
        crate::out::refuse_unmasked(p, extras.masks_ok, extras.timelines, extras.collect, &format!("{} 工程", format.app()))?;
        let out = match out {
            Some(o) if !o.is_absolute() => return Err(Error::invalid("导出工程要给完整路径")),
            Some(o) => o,
            None => {
                let dir = into.map_or_else(|| self.dir.join("导出"), Path::to_path_buf);
                let name = match p.name.trim() {
                    "" => self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    n => n.to_string(),
                };
                yunxin_interchange::free_path(&dir, &name, format)
            }
        };
        extras.font_dirs.clone_from(&self.config.font_dirs);
        yunxin_interchange::export_with(format, p, &self.dir, &out, self.config.ffmpeg_dir.as_deref(), &extras, r)
    }

    pub(crate) fn editor_reply(&self, kind: &str, out: Option<PathBuf>, input: &serde_json::Value, rep: &Reporter) -> Result<Reply> {
        let format = format_of(kind)?;
        let common = Session::project_export_options(input)?;
        let collect = common.collect;
        let timelines = common.timelines;
        let extras = Extras {
            render: common.render, collect, stems: common.stems, timelines, fps: common.fps,
            png: input.get("png").and_then(serde_json::Value::as_bool).unwrap_or(false), masks_ok: common.masks_ok, ..Default::default()
        };
        let r = self.export_editor_options(kind, out, None, extras, rep)?;
        let app = format.app();
        let mut lines = Vec::new();
        if r.left_out.iter().any(|line| line.contains("打码")) || crate::out::has_any_mask(self.project(), timelines) {
            lines.push(format!("✗ 打码带不过去：{app} 工程里没有打码，打了码的地方在那边是露着的。发出去之前一定要在那边重新打码"));
        }
        lines.push(format!("{app} 工程导出好了：{}", r.file.display()));
        if let Some(s) = &r.subtitles {
            lines.push(format!("字幕另存在旁边：{}", s.display()));
        }
        lines.push(format!("怎么打开：{}", format.how_to_open()));
        if let Some(m) = &r.media {
            lines.push(format!("旁边的素材文件夹：{}（{}搬工程时连它一起搬）", m.display(), if collect { "素材拷在里面，" } else { "生成的素材在里面，" }));
        }
        if !collect {
            lines.push("素材是按原来的位置引用的（没有拷）：素材挪了、换了电脑，要在那边重新链接".into());
        }
        if !r.left_out.is_empty() {
            lines.push(format!("这几样带不过去，要在那边自己补：{}", r.left_out.join("；")));
        }
        if !r.changed.is_empty() {
            lines.push(format!("这几样带过去了，但跟这边不完全一样：{}", r.changed.join("；")));
        }
        Ok(Reply::new(lines, json!({ "file": r.file, "subtitles": r.subtitles, "left_out": r.left_out, "changed": r.changed, "media": r.media })))
    }
}
