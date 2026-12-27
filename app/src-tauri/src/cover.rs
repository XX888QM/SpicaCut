
use crate::error::{CmdError, Res};
use crate::App;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

fn font_dirs(app: &App) -> Vec<PathBuf> {
    vec![crate::models::font_dir(app.models.store())]
}

pub fn doc(app: &App, id: &str) -> Res<Value> {
    let p = app.sessions.project(id)?;
    let (designs, main) = yunxin_engine::cover::designs_of(&p, &mut yunxin_engine::cover::fonts_of(&font_dirs(app)))?;
    Ok(json!({ "designs": designs, "main": main }))
}

static SEQ: AtomicU64 = AtomicU64::new(0);

pub fn preview(app: &App, id: &str, design: Value) -> Res<(Value, Option<PathBuf>)> {
    let d: yunxin_core::CoverDesign = serde_json::from_value(design).map_err(|e| CmdError::invalid(format!("封面文档写得不对：{e}")))?;
    let p = app.sessions.project(id)?;
    let dir = app.store.dir(id)?;
    let folder = app.dirs.cache.join("cover-preview");
    std::fs::create_dir_all(&folder)?;
    let out = folder.join(format!("{id}-{}.jpg", SEQ.fetch_add(1, Ordering::Relaxed)));
    let got = yunxin_engine::cover::draw(&p, &dir, &d, &out, Some(960), &font_dirs(app))?;
    keep_newest(&folder, &format!("{id}-"), 4);
    let picture = got.picture.as_ref().map(|(rel, _)| dir.join(rel));
    let v = json!({
        "image": out, "width": d.width, "height": d.height, "boxes": got.boxes,
        "picture": got.picture.as_ref().zip(picture.as_ref()).map(|((_, (w, h)), f)| json!({ "path": f, "width": w, "height": h })),
        "warnings": got.warnings,
    });
    Ok((v, picture))
}

fn keep_newest(folder: &std::path::Path, prefix: &str, keep: usize) {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, f) in v.into_iter().skip(keep) {
        let _ = std::fs::remove_file(f);
    }
}
