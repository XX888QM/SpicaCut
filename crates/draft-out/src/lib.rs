
mod draft;
mod root;
mod text;

pub use draft::{build_draft, build_draft_with, needs_drawing, Build};
pub use root::{custom_draft_path, drafts_root, drafts_root_in};

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use yunxin_core::{Error, ErrorCode, Fps, Project, Reporter, Result, Us};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub folder: PathBuf,
    pub left_out: Vec<String>,
    pub changed: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub size: Option<(u32, u32)>,
    pub duration: Option<Us>,
    pub audio: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Extras {
    pub render: bool,
    pub collect: bool,
    pub font_dirs: Vec<PathBuf>,
    pub fps: Option<Fps>,
    pub stems: bool,
    pub timelines: bool,
    pub masks_ok: bool,
}

pub fn export_jianying(project: &Project, project_dir: &Path, out_dir: &Path, ffmpeg_dir: Option<&Path>) -> Result<Report> {
    export_jianying_with(project, project_dir, out_dir, ffmpeg_dir, &Extras::default(), &Reporter::silent())
}

pub fn export_jianying_with(project: &Project, project_dir: &Path, out_dir: &Path, ffmpeg_dir: Option<&Path>, extras: &Extras, r: &Reporter) -> Result<Report> {
    let io = |what: &str, p: &Path, e: std::io::Error| Error::new(ErrorCode::Io, format!("{what}失败：{}（{e}）", p.display()));
    r.check()?;
    let out_dir = std::path::absolute(out_dir).map_err(|e| io("找导出位置", out_dir, e))?;
    let project_dir = std::path::absolute(project_dir).map_err(|e| io("找草稿文件夹", project_dir, e))?;
    let (Some(parent), Some(name)) = (out_dir.parent(), out_dir.file_name()) else {
        return Err(Error::invalid(format!("导出位置不对：{}，要给一个文件夹的完整路径", out_dir.display())));
    };
    if std::fs::read_dir(&out_dir).is_ok_and(|mut d| d.next().is_some()) {
        return Err(Error::invalid(format!("{} 里已经有东西了，换个名字再导，免得把原来的盖掉", out_dir.display())));
    }
    std::fs::create_dir_all(parent).map_err(|e| io("建文件夹", parent, e))?;

    if let Some(f) = extras.fps {
        if f.num == 0 || f.den == 0 || !(1.0..=120.0).contains(&f.as_f64()) {
            return Err(Error::invalid(format!("剪映草稿的帧率要在 1–120：{}/{}", f.num, f.den)));
        }
    }

    let tools = yunxin_media::Tools::locate(ffmpeg_dir).ok();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let lines: Vec<(String, Project)> = if extras.timelines && project.timelines.len() > 1 {
        project.timelines.iter().map(|t| Ok((t.name.clone(), project.timeline_project(&t.id)?))).collect::<Result<_>>()?
    } else {
        vec![(String::new(), project.clone())]
    };
    let several = lines.len() > 1;

    let part = parent.join(format!(".{}.{}.part", name.to_string_lossy(), &uuid::Uuid::new_v4().simple().to_string()[..8]));
    std::fs::create_dir(&part).map_err(|e| io("建临时文件夹", &part, e))?;
    let made = (|| -> Result<Report> {
        let shared = (extras.render || extras.collect || extras.stems).then(|| part.join(MEDIA));
        let mut folder = shared.as_deref().map(yunxin_interchange::Folder::open).transpose()?;
        let final_of = |p: &Path| p.strip_prefix(&part).map_or_else(|_| p.to_path_buf(), |rel| out_dir.join(rel));
        let mut drafts = Vec::new();
        let mut report = Report::default();
        for (k, (tl_name, p)) in lines.iter().enumerate() {
            r.check()?;
            let mut b = Build { fps: extras.fps, id: several.then(upper_id), ..Default::default() };
            if let Some(f) = folder.as_mut() {
                if extras.collect {
                    for src in media_files(p, &project_dir) {
                        r.check()?;
                        if let Some(at) = f.place_copy(&src)? {
                            b.copied.insert(src, final_of(&at));
                        }
                    }
                }
                if extras.render {
                    let fps = extras.fps.unwrap_or(p.stage.fps);
                    let fps = if fps.num == 0 || fps.den == 0 || !(1.0..=120.0).contains(&fps.as_f64()) { Fps::new(30, 1) } else { fps };
                    let mut items = Vec::new();
                    for (ti, t) in p.tracks.iter().enumerate() {
                        for c in t.clips.iter().filter(|c| needs_drawing(t, c)) {
                            let file = f.dir.join(if several { format!("透明 {}-{}.mov", k + 1, c.id.as_str()) } else { format!("透明 {}.mov", c.id.as_str()) });
                            let target = f.place_drawn(c.id.as_str(), &file)?;
                            b.drawn.insert(c.id.0.clone(), final_of(&file));
                            items.push(yunxin_interchange::Drawn { track: ti, clip: c.id.clone(), start: c.start, end: c.end(), target });
                        }
                    }
                    yunxin_interchange::draw_layers(p, &project_dir, &items, fps, yunxin_export::Codec::Png, &extras.font_dirs, r)?;
                }
                if extras.stems {
                    b.stems = f.mix_stems(p, &project_dir, several.then_some(k + 1), r)?
                        .into_iter().map(|(name, file)| (name, final_of(&file))).collect();
                }
            }
            let mut facts = |q: &Path| probe(tools.as_ref(), q);
            let (info, meta, rep) = build_draft_with(p, &project_dir, &out_dir, &mut facts, now, &b);
            let tag = |l: String| if several { format!("「{tl_name}」{l}") } else { l };
            report.left_out.extend(rep.left_out.into_iter().map(tag));
            report.changed.extend(rep.changed.into_iter().map(tag));
            drafts.push((tl_name.clone(), info, meta));
        }
        if tools.is_none() {
            report.changed.insert(0, "没找到 ffprobe，素材的宽高、长度没读到，按画布大小算的：剪映里画面大小可能不对".into());
        }
        if let (Some(f), true) = (&folder, extras.collect) {
            report.changed.push(format!("素材（{} 个）拷进了草稿文件夹里的「{MEDIA}」，剪映指着那里：原来的素材挪了也打得开", f.copied + f.reused));
        }
        if several {
            report.changed.push(format!("{} 条时间线都带过去了，在剪映里点上面的时间线名字切换", drafts.len()));
        } else if project.timelines.len() > 1 {
            report.changed.push(format!("草稿里有 {} 条时间线，只带了眼前这一条（要都带过去，勾上「几条时间线都带过去」）", project.timelines.len()));
        }
        let mut meta = drafts[0].2.clone();
        if several {
            let all: Vec<serde_json::Value> = drafts.iter().flat_map(|d| d.2["draft_materials"][0]["value"].as_array().cloned().unwrap_or_default()).collect();
            meta["draft_materials"][0]["value"] = serde_json::Value::Array(all);
            let mut list = Vec::new();
            for (tl_name, info, _) in &drafts {
                let id = info["id"].as_str().unwrap_or_default().to_string();
                let dir = part.join("Timelines").join(&id);
                std::fs::create_dir_all(&dir).map_err(|e| io("建文件夹", &dir, e))?;
                std::fs::write(dir.join("draft_info.json"), info.to_string()).map_err(|e| io("写", &dir.join("draft_info.json"), e))?;
                list.push((id, tl_name.clone()));
            }
            let (proj, layout) = timelines_json(&list, now * 1000);
            std::fs::write(part.join("Timelines").join("project.json"), proj.to_string()).map_err(|e| io("写", &part.join("Timelines/project.json"), e))?;
            std::fs::write(part.join("timeline_layout.json"), layout.to_string()).map_err(|e| io("写", &part.join("timeline_layout.json"), e))?;
        }
        let info = drafts[0].1.to_string();
        for (file, body) in [("draft_info.json", &info), ("draft_content.json", &info), ("draft_meta_info.json", &meta.to_string())] {
            std::fs::write(part.join(file), body).map_err(|e| io("写", &part.join(file), e))?;
        }
        r.check()?;
        if let Some(f) = folder.take() {
            f.commit()?;
        }
        report.folder = out_dir.clone();
        Ok(report)
    })();
    let report = match made {
        Ok(r) => r,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&part);
            return Err(e);
        }
    };
    if let Err(e) = std::fs::rename(&part, &out_dir) {
        let _ = std::fs::remove_dir_all(&part);
        return Err(io("改名", &out_dir, e));
    }
    Ok(report)
}

pub const MEDIA: &str = "素材";

fn upper_id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

fn media_files(p: &Project, dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for c in p.tracks.iter().flat_map(|t| &t.clips) {
        if let yunxin_core::Source::Video { path, .. } | yunxin_core::Source::Image { path } | yunxin_core::Source::Audio { path, .. } = &c.source {
            let f = dir.join(path);
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

pub fn timelines_json(list: &[(String, String)], now_us: i64) -> (serde_json::Value, serde_json::Value) {
    use serde_json::json;
    let main = list.first().map(|x| x.0.clone()).unwrap_or_default();
    let project = json!({
        "config": { "color_space": 0, "hdr_vivid": false, "mixed_track_mode_on": false, "render_index_track_mode_on": false, "use_float_render": false },
        "create_time": now_us, "id": main, "main_timeline_id": main,
        "timelines": list.iter().map(|(id, name)| json!({ "create_time": now_us, "id": id, "is_marked_delete": false, "name": name, "update_time": now_us })).collect::<Vec<_>>(),
        "update_time": now_us, "version": 0,
    });
    let layout = json!({
        "activeTimeline": main,
        "dockItems": [{ "dockIndex": 0, "ratio": 1, "timelineIds": list.iter().map(|x| &x.0).collect::<Vec<_>>(), "timelineNames": list.iter().map(|x| &x.1).collect::<Vec<_>>() }],
        "layoutOrientation": 1,
    });
    (project, layout)
}

fn probe(tools: Option<&yunxin_media::Tools>, path: &Path) -> Option<Facts> {
    let info = yunxin_media::probe(tools?, path).ok()?;
    Some(Facts {
        size: info.video.as_ref().map(|v| v.display_size()),
        duration: (info.duration > 0.0).then(|| yunxin_core::secs(info.duration)),
        audio: info.audio.is_some(),
    })
}

#[derive(Default)]
pub(crate) struct Notes {
    lost: Vec<(String, Vec<String>)>,
    changed: Vec<(String, Vec<String>)>,
}

impl Notes {
    pub(crate) fn lose(&mut self, what: impl Into<String>, at: &str) {
        add(&mut self.lost, what.into(), at)
    }
    pub(crate) fn change(&mut self, what: impl Into<String>, at: &str) {
        add(&mut self.changed, what.into(), at)
    }
    pub(crate) fn into_report(self, folder: PathBuf) -> Report {
        Report { folder, left_out: lines(self.lost), changed: lines(self.changed) }
    }
}

fn add(list: &mut Vec<(String, Vec<String>)>, what: String, at: &str) {
    let i = match list.iter().position(|(w, _)| *w == what) {
        Some(i) => i,
        None => {
            list.push((what, Vec::new()));
            list.len() - 1
        }
    };
    if !at.is_empty() && !list[i].1.iter().any(|a| a == at) {
        list[i].1.push(at.to_string());
    }
}

fn lines(list: Vec<(String, Vec<String>)>) -> Vec<String> {
    list.into_iter()
        .map(|(what, at)| match at.len() {
            0 => what,
            1..=5 => format!("{what}：{}", at.join("、")),
            n => format!("{what}：{} 等 {n} 处", at[..5].join("、")),
        })
        .collect()
}
