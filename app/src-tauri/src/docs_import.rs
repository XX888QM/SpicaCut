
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn pdf2(path: &Path) {
        let pages = ["1 0 0 rg 50 50 200 300 re f", "0 1 0 rg 50 50 200 300 re f"];
        let mut objs: Vec<String> = vec!["<< /Type /Catalog /Pages 2 0 R >>".into(), "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".into()];
        for c in pages {
            let n = objs.len() + 1;
            objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Contents {} 0 R >>", n + 1));
            objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()));
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offs = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offs.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for o in offs {
            out.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn cancellation_while_waiting_for_project_skips_dispatch() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let app = App::new(dirs, t.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = app.store.create(Some("等待"), crate::new_project).unwrap().id;
        let by = crate::editor::By::Ui;
        let result = std::thread::scope(|scope| {
            let (job, _) = app.sessions.with(&id, by, |_| {
                let job = scope.spawn(|| app.run_job_with(&id, FEATURE, &json!({}), by, |_| {}, |_, _| Ok(Default::default())));
                crate::busy_tests::until("任务已登记", || app.running_job(&id).is_some());
                app.cancel_feature(&id);
                Ok(job)
            }).unwrap();
            job.join().unwrap()
        });
        assert_eq!(result.unwrap_err().code, "cancelled");
        assert!(app.running_job(&id).is_none());
    }

    #[test]
    fn failed_bin_or_project_save_does_not_double_insert_on_retry() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let bins = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let app = App::new(dirs, bins, false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = app.store.create(Some("文档"), crate::new_project).unwrap().id;
        let pdf = t.path().join("讲稿.pdf");
        pdf2(&pdf);
        let dir = app.store.dir(&id).unwrap();
        let bin = dir.join("media.json");
        let project = dir.join(yunxin_engine::FILE);
        let before = app.sessions.open(&id).unwrap();
        let apply = || import(&app, &id, pdf.to_str().unwrap(), Some(0), Some(2.0));
        std::fs::write(&bin, b"invalid").unwrap();
        assert!(apply().is_err());
        assert_eq!(std::fs::read(&bin).unwrap(), b"invalid");
        assert_eq!(app.sessions.snapshot(&id).unwrap().revision, before.revision);
        std::fs::write(&bin, b"[]").unwrap();
        let backup = dir.join("old");
        std::fs::rename(&project, &backup).unwrap();
        std::fs::create_dir(&project).unwrap();
        assert!(apply().is_err());
        assert!(app.media.list(&id).unwrap().is_empty());
        assert_eq!(app.sessions.snapshot(&id).unwrap().revision, before.revision);
        std::fs::remove_dir(&project).unwrap();
        std::fs::rename(backup, &project).unwrap();
        let done = apply().unwrap();
        assert_eq!(done.items.len(), 2);
        assert_eq!(done.clips.len(), 2);
        let p = app.sessions.project(&id).unwrap();
        assert_eq!(p.tracks[yunxin_core::main_index(&p).unwrap()].clips.len(), 2);
        assert_eq!(app.media.list(&id).unwrap().len(), 2);
        assert!(app.running.lock().unwrap().is_empty());
    }

    #[test]
    fn pdf_goes_to_media_and_main_track() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let bins = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let a = Arc::new(App::new(dirs, bins, false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = a.store.create(Some("文档"), crate::new_project).unwrap().id;
        let pdf = t.path().join("讲稿.pdf");
        pdf2(&pdf);
        let got = import(&a, &id, &pdf.display().to_string(), Some(0), Some(2.0)).unwrap();
        assert_eq!(got.items.len(), 2);
        assert_eq!((got.items[0].kind.as_str(), got.items[0].width, got.items[0].height), ("image", Some(1080), Some(1440)));
        assert!(got.items[0].path.ends_with("p001.png") && got.items[1].path.ends_with("p002.png"), "{:?}", got.items);
        assert_eq!(a.media.list(&id).unwrap().len(), 2);
        assert_eq!(got.clips.len(), 2);
        let p = a.sessions.project(&id).unwrap();
        let main = &p.tracks[yunxin_core::main_index(&p).unwrap()];
        let starts: Vec<(i64, i64)> = main.clips.iter().map(|c| (c.start, c.end())).collect();
        assert_eq!(starts, [(0, 2_000_000), (2_000_000, 4_000_000)]);
        a.sessions.undo(&id, crate::editor::By::Ui).unwrap();
        assert!(a.sessions.project(&id).unwrap().tracks.iter().all(|t| t.clips.is_empty()), "一步撤销全拿掉");

        let ppt = t.path().join("旧.ppt");
        std::fs::write(&ppt, b"x").unwrap();
        let (paths, skipped) = expand(&a, &id, &[pdf.display().to_string(), ppt.display().to_string(), "/没有/这个.mp4".into()]);
        assert_eq!(paths.len(), 3, "{paths:?}");
        assert!(paths[0].ends_with("p001.png") && paths[2] == "/没有/这个.mp4");
        assert_eq!(skipped.len(), 1);
        assert!(skipped[0].message.contains("导出为 PDF"), "{}", skipped[0].message);
        let (items, _) = a.import_media(&id, &[pdf.display().to_string()]).unwrap();
        assert_eq!(items.len(), 2);
        assert!(a.running.lock().unwrap().is_empty());

        import(&a, &id, &pdf.display().to_string(), Some(0), Some(2.0)).unwrap();
        let ppt = export_slides(&a, &id, SlidesFormat::Pptx, None, None, None, None, None).unwrap();
        assert_eq!(ppt.pages, 2);
        assert!(Path::new(&ppt.path).starts_with(a.export_dir()) && ppt.path.ends_with(".pptx"), "{}", ppt.path);
        let again = export_slides(&a, &id, SlidesFormat::Pptx, None, None, None, None, None).unwrap();
        assert!(again.path.ends_with(" 2.pptx"), "{}", again.path);
        assert_eq!(import(&a, &id, &ppt.path, None, None).unwrap().items.len(), 2);
        let one = export_slides(&a, &id, SlidesFormat::Jpg, Some(t.path().display().to_string()), Some(360), Some(vec![500_000]), Some("1:1".into()), Some("cover".into())).unwrap();
        assert_eq!(one.pages, 1);
        assert!(one.lines[0].contains("360×360"));
        assert!(Path::new(&one.path).join("01 讲稿 第1页.jpg").is_file(), "{}", one.path);
        assert_eq!(export_slides(&a, &id, SlidesFormat::Pdf, Some("相对.pdf".into()), None, None, None, None).unwrap_err().code, "invalid");
    }

    #[test]
    fn text_pptx_imports_and_lists_what_was_left_out() {
        let t = tempfile::tempdir().unwrap();
        let dirs = crate::dirs::Dirs::new(t.path().join("data"), t.path().join("cache"), &t.path().join("movies"));
        let bins = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let a = Arc::new(App::new(dirs, bins, false, None, Arc::new(|_: &str, _| {})).unwrap());
        let id = a.store.create(Some("文档"), crate::new_project).unwrap().id;
        let ppt = t.path().join("汇报.pptx");
        let ns = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
        let text = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="t"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="6000000" cy="1000000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="3200"/><a:t>门店介绍</a:t></a:r></a:p></p:txBody></p:sp>"#;
        let chart = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="3" name="c"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="3000000"/><a:ext cx="6000000" cy="3000000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"/></a:graphic></p:graphicFrame>"#;
        let parts = [
            ("ppt/presentation.xml", format!(r#"<p:presentation {ns}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#)),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"#.into()),
            ("ppt/slides/slide1.xml", format!("<p:sld {ns}><p:cSld><p:spTree>{text}{chart}</p:spTree></p:cSld></p:sld>")),
        ];
        let mut z = zip::ZipWriter::new(std::fs::File::create(&ppt).unwrap());
        for (name, xml) in parts {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, xml.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        let got = import(&a, &id, &ppt.display().to_string(), Some(0), None).unwrap();
        assert_eq!((got.items.len(), got.clips.len()), (1, 1));
        assert!(got.items[0].path.ends_with("p001.png"), "{:?}", got.items);
        assert_eq!(got.missing, ["第 1 页的图表"]);
        let (paths, skipped) = expand(&a, &id, &[ppt.display().to_string()]);
        assert!(paths.len() == 1 && paths[0].ends_with("p001.png"), "{paths:?}");
        assert!(skipped.len() == 1 && skipped[0].message.starts_with("导进来了") && skipped[0].message.contains("第 1 页的图表"), "{skipped:?}");
    }
}
