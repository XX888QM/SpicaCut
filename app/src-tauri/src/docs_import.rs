
use crate::error::{CmdError, Res};
use crate::media::{MediaItem, Skipped};
use crate::App;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

const FEATURE: &str = "yunxin.docs-import";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocsImported {
    pub items: Vec<MediaItem>,
    pub clips: Vec<String>,
    pub lines: Vec<String>,
    pub missing: Vec<String>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

pub fn import(app: &App, id: &str, path: &str, at: Option<i64>, per_page_secs: Option<f64>) -> Res<DocsImported> {
    if !Path::new(path).is_absolute() {
        return Err(CmdError::invalid("要给完整路径"));
    }
    let mut input = json!({ "path": path });
    if let Some(at) = at {
        input["at"] = json!(at.max(0) as f64 / 1e6);
    }
    if let Some(s) = per_page_secs {
        input["perPage"] = json!(s);
    }
    let bad = yunxin_engine::inputs::check(FEATURE, &input);
    if !bad.is_empty() {
        return Err(CmdError::invalid(format!("「导入 PDF / PPT」的输入不对：{}", bad.join("；"))));
    }
    let per_page = per_page_secs.map_or(yunxin_engine::docs::PER_PAGE, yunxin_core::secs);
    let mut items = Vec::new();
    let out = app.run_job_with(id, FEATURE, &input, crate::editor::By::Ui, |_| {}, |s, r| {
        let mut saved = None;
        let io = |e: CmdError| yunxin_core::Error::new(yunxin_core::ErrorCode::Io, e.message);
        let result = s.docs_import_with(Path::new(path), at, per_page, r, |files| {
            let mut got = Vec::with_capacity(files.len());
            for file in files {
                r.check()?;
                got.push(app.media.probe(file).map_err(io)?);
            }
            let guard = app.media.lock();
            let old = app.media.list(id).map_err(io)?;
            let mut bin = old.clone();
            items = crate::media::Media::merge_items(&mut bin, got);
            r.check()?;
            app.media.save(id, &bin).map_err(io)?;
            saved = Some((guard, old));
            Ok(())
        });
        if let (Err(e), Some((_guard, old))) = (&result, saved) {
            app.media.save(id, &old).map_err(|rollback| CmdError::new("io", format!("{}；素材栏恢复失败：{}", e.message, rollback.message)))?;
        }
        Ok(result?)
    })?;
    Ok(DocsImported { items, clips: strings(&out.data["clips"]), lines: out.lines, missing: strings(&out.data["missing"]) })
}

pub fn expand(app: &App, id: &str, paths: &[String]) -> (Vec<String>, Vec<Skipped>) {
    let (mut out, mut skipped) = (Vec::new(), Vec::new());
    for p in paths {
        let path = Path::new(p);
        if !(path.is_absolute() && path.is_file() && yunxin_engine::docs::is_doc(path)) {
            out.push(p.clone());
            continue;
        }
        match app.run_feature(id, FEATURE, &json!({ "path": p })) {
            Ok(v) => {
                out.extend(strings(&v["data"]["files"]));
                let missing = strings(&v["data"]["missing"]);
                if !missing.is_empty() {
                    skipped.push(Skipped { path: p.clone(), message: format!("导进来了，但{}没带过来（软件画不了；要跟原样一模一样，先导出成 PDF 再导）", missing.join("；")) });
                }
            }
            Err(e) => skipped.push(Skipped { path: p.clone(), message: e.message }),
        }
    }
    (out, skipped)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlidesFormat {
    Png,
    Jpg,
    Zip,
    Pdf,
    Pptx,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlidesExported {
    pub path: String,
    pub pages: u64,
    pub lines: Vec<String>,
}

pub fn export_slides(app: &App, id: &str, format: SlidesFormat, path: Option<String>, size: Option<u32>, at_us: Option<Vec<i64>>, frame: Option<String>, fill: Option<String>) -> Res<SlidesExported> {
    let path = match path {
        Some(p) if !Path::new(&p).is_absolute() => return Err(CmdError::invalid("要给完整路径")),
        Some(p) => p,
        None => {
            let d = app.export_dir();
            std::fs::create_dir_all(&d)?;
            d.display().to_string()
        }
    };
    let f = ["png", "jpg", "zip", "pdf", "pptx"][format as usize];
    let mut input = json!({ "format": f, "path": path });
    if let Some(s) = size {
        input["size"] = json!(s);
    }
    if let Some(at) = at_us {
        input["at"] = json!(at.iter().map(|t| *t.max(&0) as f64 / 1e6).collect::<Vec<_>>());
    }
    if let Some(frame) = frame {
        crate::export::parse_frame(&frame)?;
        input["frame"] = json!(frame);
    }
    if let Some(fill) = fill {
        input["fill"] = json!(fill);
    }
    let out = app.run_feature(id, "yunxin.export-slides", &input)?;
    Ok(SlidesExported { path: out["data"]["file"].as_str().unwrap_or_default().into(), pages: out["data"]["pages"].as_u64().unwrap_or(0), lines: strings(&out["lines"]) })
}
