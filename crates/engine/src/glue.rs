
use crate::out::ExportSpec;
use crate::session::{Reply, Session};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use yunxin_core::{secs, Error, Op, Reporter};
use yunxin_mcp::{Action, Editor, Note, Say};

fn say(e: Error) -> Say {
    Say(e.message)
}
fn reply(r: Reply) -> yunxin_mcp::Reply {
    yunxin_mcp::Reply { lines: r.lines, data: r.data }
}

pub fn noted(note: &Note) -> Reporter {
    let note = note.clone();
    Reporter::new(move |p| note.set(if p.total > 0 { format!("{} {:.0}% {}", p.task, p.fraction() * 100.0, p.message) } else { format!("{} {}", p.task, p.message) }))
}

pub fn brief(s: &Session) -> yunxin_mcp::Reply {
    yunxin_mcp::Reply::lines(s.brief().lines())
}

pub fn apply(s: &mut Session, ops: &[Op], notes: &[String]) -> Result<yunxin_mcp::Reply, Say> {
    let ids = s.apply_noted(ops, notes, "AI 改时间线").map_err(say)?;
    let mut lines = vec![format!("改好了（{} 步）", ops.len())];
    if !ids.is_empty() {
        lines.push(format!("新建的：{}", ids.iter().map(|i| i.0.as_str()).collect::<Vec<_>>().join("、")));
    }
    lines.extend(s.brief().lines().map(String::from));
    Ok(yunxin_mcp::Reply { lines, data: json!({ "created": ids }) })
}

pub fn undo(s: &mut Session, one_click: bool) -> Result<yunxin_mcp::Reply, Say> {
    if one_click {
        let n = s.undo_one_click().map_err(say)?;
        return Ok(yunxin_mcp::Reply::lines([format!("一键成片整个撤回了（{n} 步）")]));
    }
    Ok(yunxin_mcp::Reply::lines([match s.undo().map_err(say)? {
        Some(l) => format!("撤销了：{l}"),
        None => "没有可以撤销的了".into(),
    }]))
}

pub fn export(s: &Session, spec: &yunxin_mcp::ExportSpec, note: &Note) -> Result<yunxin_mcp::Reply, Say> {
    let range = (spec.from.is_some() || spec.to.is_some()).then(|| (secs(spec.from.unwrap_or(0.0)), spec.to.map_or(i64::MAX, secs)));
    let mine = ExportSpec { fps: spec.fps.map(|f| f.round() as u32), uhd: spec.uhd, range, ..Default::default() };
    s.export(&mine, &noted(note)).map(reply).map_err(say)
}

pub fn frames(s: &Session, times: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
    let p = s.project();
    let dur = yunxin_core::duration(p);
    if dur <= 0 {
        return Err(Say("片子是空的，没有画面".into()));
    }
    let gpu = yunxin_render::Gpu::new().map_err(|e| Say(format!("显卡用不了：{e}")))?;
    let fonts = || s.fonts();
    let mut ordinary = None;
    let (sw, sh) = (p.stage.width as f64, p.stage.height as f64);
    let size = |long: f64| {
        let k = long / sw.max(sh);
        (((sw * k / 2.0).round() * 2.0) as u32, ((sh * k / 2.0).round() * 2.0) as u32)
    };
    let out = size(if times.is_empty() { 320.0 } else if times.len() == 1 { 800.0 } else { 480.0 });
    let full = size(sw.max(sh).min(1280.0).max(out.0.max(out.1) as f64));
    let mut protected = None;
    let mut gate = crate::out::StillGate::new(p, &s.dir, &s.config.font_dirs, crate::out::FaceCheck::Auto(&s.config));
    let mut shot = |t: f64| -> Result<(Vec<u8>, bool), Say> {
        use yunxin_render::{Background, Frame, Image, Layer, Source};
        let at = secs(t).clamp(0, dur - 1);
        let failed = |e| Say(format!("画不出第 {t} 秒：{e}"));
        let r = Reporter::silent();
        if !gate.checks_faces_at(at) {
            let (pr, src) = ordinary.get_or_insert_with(|| {
                let source = yunxin_templates::gpu::TemplateSources::new(yunxin_render::FileSources::new(&s.dir), &gpu, fonts(), &s.dir, out);
                (yunxin_render::ProjectRenderer::new(&gpu, fonts()), source)
            });
            pr.render_at(p, at, out, src).map_err(failed)?;
            if let Some(e) = src.error.take() {
                return Err(Say(format!("第 {t} 秒画不全：{e}")));
            }
            let px = pr.compositor().read_rgba().map_err(failed)?;
            gate.check(at, &px, out, out, &r).map_err(say)?;
            return Ok((px, false));
        }
        let (pr, source) = if let Some(pair) = &mut protected {
            pair
        } else {
            let tools = yunxin_media::Tools::locate(s.config.ffmpeg_dir.as_deref()).map_err(|e| Say(e.to_string()))?;
            let media = yunxin_export::MediaSources::new(&tools, &s.dir, size(sw.max(sh).min(1920.0)));
            let source = yunxin_templates::gpu::TemplateSources::new(media, &gpu, fonts(), &s.dir, full);
            protected.insert((yunxin_render::ProjectRenderer::new(&gpu, fonts()), source))
        };
        pr.render_at(p, at, full, source).map_err(failed)?;
        source.inner.end_frame();
        if let Some(e) = source.error.take().or_else(|| source.inner.error.take()).or_else(|| pr.warnings().first().cloned()) {
            return Err(Say(format!("第 {t} 秒画不全：{e}")));
        }
        let px = pr.compositor().read_rgba().map_err(failed)?;
        gate.check(at, &px, full, full, &r).map_err(say)?;
        if full == out {
            return Ok((px, false));
        }
        let pic = Image::from_rgba8(&gpu, full.0, full.1, &px, true);
        let dims = [out.0 as f32, out.1 as f32];
        let mut frame = Frame::new(out.0, out.1).with(Layer::new(Source::Image(&pic), dims, dims.map(|v| v / 2.0)));
        frame.background = Background::Color([0.0; 4]);
        pr.compositor().render(&frame).map_err(failed)?;
        let mut px = pr.compositor().read_rgba().map_err(failed)?;
        let extra = gate.check_thumbnail(at, &mut px, out, &r).map_err(say)?;
        Ok((px, extra))
    };
    let png = |w: u32, h: u32, rgba: &[u8], extra: bool| -> Result<Vec<u8>, Say> {
        let mut bytes = Vec::new();
        yunxin_render::harness::encode_png(&mut bytes, w, h, rgba, extra).map_err(|e| Say(format!("存不了图：{e}")))?;
        Ok(bytes)
    };
    if times.is_empty() {
        let (cw, ch) = out;
        let (gw, gh) = (cw * 4, ch * 3);
        let mut grid = vec![0u8; (gw * gh * 4) as usize];
        let mut extra = false;
        for i in 0..12u32 {
            let t = yunxin_core::to_secs(dur) * (i as f64 + 0.5) / 12.0;
            let (px, covered) = shot(t)?;
            extra |= covered;
            let (ox, oy) = ((i % 4) * cw, (i / 4) * ch);
            for y in 0..ch {
                let from = (y * cw * 4) as usize;
                let to = (((oy + y) * gw + ox) * 4) as usize;
                grid[to..to + (cw * 4) as usize].copy_from_slice(&px[from..from + (cw * 4) as usize]);
            }
        }
        return Ok(vec![png(gw, gh, &grid, extra)?]);
    }
    let (w, h) = out;
    times.iter().map(|&t| shot(t).and_then(|(px, extra)| png(w, h, &px, extra))).collect()
}

pub fn actions() -> Vec<Action> {
    actions_for(false)
}

pub fn actions_for(customer: bool) -> Vec<Action> {
    let mut actions: Vec<Action> = crate::tools::actions()
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| Action {
            id: a["id"].as_str().unwrap_or_default().into(),
            title: a["title"].as_str().unwrap_or_default().into(),
            description: a["description"].as_str().unwrap_or_default().into(),
            input: a["id"].as_str().and_then(crate::inputs::input).unwrap_or_else(|| a["input"].clone()),
            effects: a["effects"].as_str().unwrap_or("write").into(),
        })
        .collect();
    if customer {
        if let Some(a) = actions.iter_mut().find(|a| a.id == "yunxin.pic-cutout") {
            a.description = "clips?（视频和图片，不填是全部画面）；mode?：0 快速人像 / 1 人像细节（默认） / 3 色度抠像（无需模型）；off: true 关掉并保留遮罩。抠像后背景透明，下面垫一层画面或颜色就能换背景。".into();
            let mode = &mut a.input["properties"]["mode"];
            mode["enum"] = json!([1, 0, 3]);
            for key in ["labels", "labels_en"] {
                if let Some(labels) = mode[key].as_object_mut() {
                    labels.retain(|k, _| matches!(k.as_str(), "0" | "1" | "3"));
                }
            }
        }
    }
    actions
}

pub fn run(s: &mut Session, name: &str, input: &Value, note: &Note) -> Result<yunxin_mcp::Reply, Say> {
    s.run(name, input, &noted(note)).map(reply).map_err(say)
}

pub fn confirmed_input(p: &yunxin_core::Project, name: &str, input: &Value, confirmed: bool) -> Result<Value, Say> {
    let mut input = input.clone();
    let id = name.strip_prefix("yunxin.").unwrap_or(name);
    if id != "export-jianying" && crate::nle::feature_format(id).is_none() {
        return Ok(input);
    }
    if let Some(o) = input.as_object_mut() {
        o.remove("masks_ok");
    }
    let all = input.get("timelines").and_then(Value::as_bool).unwrap_or(false);
    let names = crate::out::masked_names(p, all);
    if names.is_empty() {
        return Ok(input);
    }
    if !confirmed {
        return Err(Say(format!(
            "「{name}」要往外发：这几段打了码（{}），导过去那边没有打码、会露脸。先把这句告诉用户，用户同意了带上 _confirmed: true 再调",
            names.join("、")
        )));
    }
    if let Some(o) = input.as_object_mut() {
        o.insert("masks_ok".into(), Value::Bool(true));
    }
    Ok(input)
}

pub struct OneSession {
    s: Mutex<Session>,
    id: String,
}

impl OneSession {
    pub fn new(s: Session) -> Arc<OneSession> {
        let id = s.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "p1".into());
        Arc::new(OneSession { s: Mutex::new(s), id })
    }
    pub fn session(&self) -> MutexGuard<'_, Session> {
        self.s.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn mine(&self, project: &str) -> Result<MutexGuard<'_, Session>, Say> {
        if !project.is_empty() && project != self.id {
            return Err(Say(format!("没有这个工程：{project}（现在开的是 {}）", self.id)));
        }
        Ok(self.session())
    }
}

impl Editor for OneSession {
    fn projects(&self) -> Result<Vec<yunxin_mcp::Project>, Say> {
        let s = self.session();
        let p = s.project();
        Ok(vec![yunxin_mcp::Project {
            id: self.id.clone(),
            name: if p.name.is_empty() { self.id.clone() } else { p.name.clone() },
            path: s.dir.to_string_lossy().into_owned(),
            opened_at: 1,
            duration: Some(yunxin_core::to_secs(yunxin_core::duration(p))),
        }])
    }
    fn create(&self, _: &str) -> Result<yunxin_mcp::Project, Say> {
        Err(Say("这里一次只开一个草稿，新建草稿用 yunxin new".into()))
    }
    fn open(&self, project: &str) -> Result<(), Say> {
        self.mine(project).map(|_| ())
    }
    fn import(&self, project: &str, files: &[String]) -> Result<Vec<String>, Say> {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        self.mine(project)?.import(&files, true).map_err(say)
    }
    fn brief(&self, project: &str) -> Result<yunxin_mcp::Reply, Say> {
        Ok(brief(&*self.mine(project)?))
    }
    fn apply(&self, project: &str, ops: &[Op], notes: &[String]) -> Result<yunxin_mcp::Reply, Say> {
        apply(&mut *self.mine(project)?, ops, notes)
    }
    fn undo(&self, project: &str, one_click: bool) -> Result<yunxin_mcp::Reply, Say> {
        undo(&mut *self.mine(project)?, one_click)
    }
    fn export(&self, project: &str, spec: &yunxin_mcp::ExportSpec, note: &Note) -> Result<yunxin_mcp::Reply, Say> {
        export(&*self.mine(project)?, spec, note)
    }
    fn frames(&self, project: &str, times: &[f64]) -> Result<Vec<Vec<u8>>, Say> {
        frames(&*self.mine(project)?, times)
    }
    fn actions(&self) -> Result<Vec<Action>, Say> {
        let customer = self.session().config.customer;
        Ok(actions_for(customer))
    }
    fn run(&self, project: &str, name: &str, input: &Value, confirmed: bool, note: &Note) -> Result<yunxin_mcp::Reply, Say> {
        let mut s = self.mine(project)?;
        let input = confirmed_input(s.project(), name, input, confirmed)?;
        run(&mut s, name, &input, note)
    }
}

pub fn agent_tools(one: Arc<OneSession>) -> yunxin_mcp::agent::AgentTools {
    yunxin_mcp::agent::AgentTools::new(one, yunxin_mcp::Edition::from_env())
}

#[cfg(test)]
mod tests {
    use super::*;
    use yunxin_core::{Clip, Color, FaceMask, Source};
    use yunxin_vision::face::{FaceBox, FaceDetector};

    struct PreviewFace {
        full: bool,
        persistent: bool,
        comparison: Option<bool>,
        source_visits: usize,
    }

    impl FaceDetector for PreviewFace {
        fn zooms(&self) -> bool { true }
        fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
            let preview = matches!((w, h), (216, 384) | (326, 576) | (542, 960));
            if (w, h) == (720, 1280) {
                self.source_visits += 1;
                if self.source_visits == 2 {
                    match self.comparison {
                        Some(false) => return Err(Error::invalid("复查失败")),
                        Some(true) => return Ok(vec![FaceBox { x: 0.3, y: 0.2, w: 0.2, h: 0.3, conf: 0.99 }]),
                        None => {}
                    }
                }
            }
            if (preview || self.full && (w, h) == (720, 1280)) && (self.persistent || bgr.iter().all(|v| *v > 230)) {
                return Ok(vec![FaceBox { x: 0.2, y: 0.2, w: 12.0 / w as f64, h: 16.0 / h as f64, conf: 0.69 }]);
            }
            Ok(vec![])
        }
    }

    #[test]
    fn assistant_checks_source_and_final_pixels_and_marks_only_extra_covers() {
        let dir = std::env::temp_dir().join(format!("yx-preview-check-{}", std::process::id()));
        let mut session = Session::blank(&dir, "", crate::Config::default());
        let mut p = session.project().clone();
        let mut c = Clip::new("masked".into(), Source::Solid { color: Color([255; 4]) }, 0, 0, 500_000);
        c.face_mask = Some(FaceMask { faces: true, ok: true, fps: 30.0, cell: 0.05, frames: vec![vec![]; 15], ..Default::default() });
        p.tracks[0].clips = vec![c, Clip::new("plain".into(), Source::Solid { color: Color([255; 4]) }, 500_000, 0, 500_000)];
        session.editor = yunxin_core::Editor::new(p.clone());
        let det = |full, persistent, comparison| Some(crate::out::FaceSource(Arc::new(move || Box::new(PreviewFace { full, persistent, comparison, source_visits: 0 }))));
        session.config.face_detector = det(false, false, None);
        let tagged = |png: &[u8]| {
            let marker = b"tEXtYunxinPreviewMask\0extra";
            let idat = png.windows(4).position(|v| v == b"IDAT").unwrap();
            png[..idat].windows(marker.len()).any(|v| v == marker)
        };
        let pair = frames(&session, &[0.1, 0.8, 0.1, 0.8]).unwrap();
        assert!(tagged(&pair[0]) && !tagged(&pair[1]));
        assert_eq!(pair[..2], pair[2..]);
        assert!(tagged(&frames(&session, &[]).unwrap()[0]));
        assert!(tagged(&frames(&session, &[0.1]).unwrap()[0]));
        assert_eq!(session.project().to_json(), p.to_json());
        for (full, persistent, comparison) in [(true, false, None), (false, true, None), (false, false, Some(true)), (false, false, Some(false))] {
            session.config.face_detector = det(full, persistent, comparison);
            assert!(frames(&session, &[0.1, 0.8]).unwrap_err().0.contains("还能认出脸"));
        }
        session.config.face_detector = det(false, false, None);
        for (ok, leaks) in [(false, vec![]), (true, vec![100_000])] {
            let mut invalid = p.clone();
            let mask = invalid.tracks[0].clips[0].face_mask.as_mut().unwrap();
            (mask.ok, mask.leaks) = (ok, leaks);
            session.editor = yunxin_core::Editor::new(invalid);
            assert!(frames(&session, &[0.1]).unwrap_err().0.contains("还能认出脸"));
        }
        let mut missing = p.clone();
        for clip in &mut missing.tracks[0].clips {
            clip.visual.lut = Some("missing.cube".into());
        }
        session.editor = yunxin_core::Editor::new(missing);
        for order in [[0.1, 0.8], [0.8, 0.1]] {
            assert!(frames(&session, &order).unwrap_err().0.contains("画不全"));
        }
        p.tracks[0].clips[0].source = Source::Video { path: "missing.mp4".into(), duration: Some(500_000) };
        session.editor = yunxin_core::Editor::new(p);
        assert!(frames(&session, &[0.1]).unwrap_err().0.contains("画不全"));
    }
}
