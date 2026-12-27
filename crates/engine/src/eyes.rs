
use crate::session::{io_err, oops, write_atomic, Reply, Session};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use yunxin_core::{
    fmt_time, Clip, Error, FaceMask, Id, MaskPick, MaskRegion, Op, Reporter, Result, Source, Speed, Steady, TrackKind, Us,
};
use yunxin_vision::face::{FaceDetector, FacePlan, MaskSpec, Pick, Sink};
use yunxin_vision::steady::Level;

const SEPARATED: &str = ".yunxin/separated.json";

pub(crate) fn first_in(dir: &Path) -> PathBuf {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    v.sort();
    v.into_iter().next().unwrap_or_else(|| dir.into())
}

fn draw_mosaic(file: &Path, from: Us, length: Us, plan: &FacePlan, sink: &mut Sink, r: &Reporter) -> Result<()> {
    let f = yunxin_vision::ffmpeg::Facts { w: plan.w, h: plan.h, fps: plan.fps, rate: plan.rate.clone() };
    let (lw, lh) = yunxin_vision::face::look_size(plan.w, plan.h);
    let (w, h) = (lw as u32, lh as u32);
    let cell = plan.cell as f32 * w as f32 / plan.w.max(1) as f32;
    let gpu = yunxin_render::Gpu::new().map_err(|e| oops(format!("显卡用不了：{e}")))?;
    let mut comp = yunxin_render::Compositor::new(&gpu);
    let mut img: Option<yunxin_render::Image> = None;
    for (k, frame) in yunxin_vision::ffmpeg::Frames::video(file, from, Some(length), &f, w, h, "rgba")?.enumerate() {
        r.check()?;
        let rgba = frame?;
        let image = match &img {
            Some(i) => {
                i.write_rgba8(&gpu, &rgba, false);
                i
            }
            None => img.insert(yunxin_render::Image::from_rgba8(&gpu, w, h, &rgba, false)),
        };
        let mut layer = yunxin_render::Layer::new(yunxin_render::Source::Image(image), [w as f32, h as f32], [w as f32 / 2.0, h as f32 / 2.0]);
        layer.regions = plan.regions.get(k).into_iter().flatten().map(|g| yunxin_render::Region { rect: [g.x as f32, g.y as f32, g.w as f32, g.h as f32], ellipse: g.oval, feather: 0.0, kind: yunxin_render::RegionKind::Mosaic(cell) }).collect();
        comp.render(&yunxin_render::Frame::new(w, h).with(layer)).map_err(|e| oops(format!("打码画不出来：{e}")))?;
        let px = comp.read_rgba().map_err(|e| oops(format!("打码画不出来：{e}")))?;
        sink(&px, w, h)?;
    }
    Ok(())
}

fn when(c: &Clip, moments: &[Us]) -> String {
    let mut t: Vec<Us> = moments.iter().map(|&m| yunxin_core::query::time_of_moment_ext(c, m)).collect();
    t.sort_unstable();
    let mut out: Vec<Us> = Vec::new();
    for x in t {
        if out.last().is_none_or(|l| x - l > 500_000) {
            out.push(x);
        }
    }
    let more = if out.len() > 8 { " 等" } else { "" };
    format!("{}{more}", out.iter().take(8).map(|&x| fmt_time(x)).collect::<Vec<_>>().join("、"))
}

fn still_of(info: &yunxin_media::MediaInfo, at: Us) -> (f64, f64) {
    let fps = info.video.as_ref().map_or(30.0, |v| v.fps);
    (yunxin_core::still_frame(at, fps, Some(yunxin_core::secs(info.video_duration))), fps)
}

fn separated_audio<'a>(p: &'a yunxin_core::Project, video: &Clip, rec: &Value) -> Option<&'a Clip> {
    if video.link.is_none() || rec["source"] != json!(video.source) {
        return None;
    }
    let aid = rec["aid"].as_str()?;
    let suffix = aid.strip_prefix(video.id.as_str())?;
    let number = suffix.strip_prefix("-vocals").or_else(|| suffix.strip_prefix("-music"))?;
    if !number.is_empty() && !number.strip_prefix('-')?.parse::<u32>().is_ok_and(|n| n >= 2 && number == format!("-{n}")) {
        return None;
    }
    let (_, paired) = yunxin_core::query::find_clip(p, &Id::from(aid))?;
    let Source::Audio { path, .. } = &paired.source else { return None };
    let (folder, file) = path.strip_prefix("assets/云鑫/人声分离/")?.split_once('/')?;
    (paired.link == video.link && rec["made"] == *path && !matches!(folder, "" | "." | "..") && matches!(file, "vocals.wav" | "accompaniment.wav")).then_some(paired)
}

fn separation_targets(p: &yunxin_core::Project, ids: &[Id], records: &Value) -> Vec<Id> {
    let mut skip = std::collections::HashSet::new();
    for id in ids {
        let Some((_, c)) = yunxin_core::query::find_clip(p, id) else { continue };
        if matches!(c.source, Source::Video { .. }) {
            if let Some(a) = separated_audio(p, c, &records[id.as_str()]) {
                skip.insert(a.id.clone());
            }
        }
    }
    ids.iter().filter(|id| skip.insert((*id).clone())).cloned().collect()
}

impl Session {
    pub(crate) fn ear(&self, rel: &str) -> String {
        let map: serde_json::Map<String, Value> = std::fs::read_to_string(self.dir.join(SEPARATED)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        map.get(rel).and_then(Value::as_str).map(String::from).unwrap_or_else(|| rel.to_string())
    }

    fn sherpa_bin(&self, name: &str) -> Result<PathBuf> {
        self.config.sherpa_bin(name)
    }

    pub(crate) fn yunet(&self) -> Result<yunxin_vision::face::yunet::YuNet> {
        self.config.yunet()
    }

    pub(crate) fn face_mesh(&self) -> Result<Option<yunxin_vision::face::mesh::FaceMesh>> {
        let Some(model) = self.config.face_mesh_model.as_ref().filter(|m| m.is_file()) else { return Ok(None) };
        let lib = self.sherpa_bin(if cfg!(target_os = "macos") { "lib/libonnxruntime.dylib" } else { "lib/libonnxruntime.so" })?;
        yunxin_vision::face::mesh::FaceMesh::new(model, &lib).map(Some)
    }

    fn video_clips(&self, ids: &[Id]) -> Result<Vec<(usize, Clip)>> {
        let p = self.project();
        let all: Vec<(usize, Clip)> = p.tracks.iter().enumerate().flat_map(|(ti, t)| t.clips.iter().map(move |c| (ti, c.clone()))).collect();
        if ids.is_empty() {
            return Ok(all.into_iter().filter(|(_, c)| matches!(c.source, Source::Video { .. } | Source::Freeze { .. } | Source::Image { .. } | Source::Compound { .. })).collect());
        }
        ids.iter().map(|id| all.iter().find(|(_, c)| &c.id == id).cloned().ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))).collect()
    }

    pub fn mask_faces(&mut self, clips: &[Id], r: &Reporter) -> Result<Reply> {
        let mut det = self.yunet()?;
        self.mask_with(clips, None, Some(&mut det), r)
    }

    pub fn mask_faces_with(&mut self, clips: &[Id], det: &mut dyn FaceDetector, r: &Reporter) -> Result<Reply> {
        self.mask_with(clips, None, Some(det), r)
    }

    pub fn mask_box(&mut self, clip: &Id, pick: Pick, r: &Reporter) -> Result<Reply> {
        let faces = yunxin_core::query::find_clip(self.project(), clip).and_then(|(_, c)| c.face_mask.as_ref()).is_some_and(|m| m.faces);
        let mut det = if faces { Some(self.yunet().map_err(|e| oops(format!("这段以前挡过脸，再框一处要连脸一起重新查：{e}")))?) } else { None };
        self.mask_with(std::slice::from_ref(clip), Some(pick), det.as_mut().map(|d| d as &mut dyn FaceDetector), r)
    }

    pub fn mask_with(&mut self, clips: &[Id], pick: Option<Pick>, mut det: Option<&mut dyn FaceDetector>, r: &Reporter) -> Result<Reply> {
        let list = self.video_clips(clips)?;
        let p = self.project().clone();
        let (mut ops, mut notes, mut skipped, mut leaks, mut spots, mut follows) = (Vec::new(), Vec::new(), Vec::<String>::new(), Vec::<Value>::new(), Vec::<String>::new(), Vec::<Value>::new());
        let (mut done, mut none, mut unchecked) = (0, 0, 0);
        for (ti, c) in &list {
            let t = &p.tracks[*ti];
            let path = match &c.source {
                Source::Video { path, .. } | Source::Freeze { path, .. } if !t.locked && !t.hidden => path.clone(),
                Source::Video { .. } | Source::Freeze { .. } => {
                    skipped.push(format!("{}（轨道{}）", c.id, if t.locked { "锁着" } else { "隐藏了" }));
                    continue;
                }
                Source::Image { .. } => {
                    skipped.push(format!("{}（照片还不能打码）", c.id));
                    continue;
                }
                Source::Compound { .. } => {
                    skipped.push(format!("{}（复合片段里的，先解开）", c.id));
                    continue;
                }
                _ => {
                    return Err(oops(format!("片段 {} 不是视频", c.id)));
                }
            };
            let file = self.abs(&path);
            let info = self.probe(&path)?;
            let fps = info.video.as_ref().ok_or_else(|| oops("这段不是视频"))?.fps;
            let video_end = yunxin_core::secs(info.video_duration);
            let frame_us = (1e6 / fps).ceil() as Us;
            let align = |m| (yunxin_core::video_frame(m, fps, Some(video_end)) * 1e6 / fps).round() as Us;
            let still = match c.source {
                Source::Freeze { at, .. } => {
                    let (n, fps) = still_of(&info, at);
                    Some((at, (n * 1e6 / fps).round() as Us))
                }
                _ => None,
            };
            let old = c.face_mask.as_ref();
            let mut kept: Vec<MaskRegion> = match (still, old) {
                (Some((at, _)), Some(m)) if m.covers(at) => m.at(at).iter().filter(|g| !g.oval).copied().collect(),
                (Some(_), Some(m)) => m.picks.iter().map(|q| MaskRegion { x: q.x, y: q.y, w: q.w, h: q.h, oval: false }).collect(),
                _ => Vec::new(),
            };
            let picks = if still.is_some() { Vec::new() } else { old.map(|m| m.picks.iter().map(|q| Pick { at: align(q.at), x: q.x, y: q.y, w: q.w, h: q.h }).collect()).unwrap_or_default() };
            let mut spec = MaskSpec { faces: pick.is_none() || old.is_some_and(|m| m.faces), picks };
            if let Some(q) = pick {
                let q = Pick { at: still.map_or_else(|| align(q.at), |(_, shown)| shown), ..q };
                if still.is_some() {
                    let mut same = MaskSpec { faces: false, picks: kept.iter().map(|g| Pick { at: q.at, x: g.x, y: g.y, w: g.w, h: g.h }).collect() };
                    same.add_pick(q);
                    same.picks.pop();
                    kept = same.picks.iter().map(|p| MaskRegion { x: p.x, y: p.y, w: p.w, h: p.h, oval: false }).collect();
                }
                spec.add_pick(q);
            }
            if spec.faces && det.is_none() {
                return Err(oops("挡人脸要用人脸模型逐帧复查，没给找脸的工具"));
            }
            r.report("打码", done as u64, list.len() as u64, &format!("片段 {}", c.id));
            let (from, to) = match still {
                Some((_, shown)) => (shown, shown + frame_us / 2),
                None => {
                    let (lo, hi) = t.clips.iter().position(|x| x.id == c.id).and_then(|ci| yunxin_core::query::clip_visible_source_span(t, ci)).unwrap_or((c.src_in, c.src_out));
                    (align(lo), hi)
                }
            };
            let tail_pad = if still.is_none() && (c.reverse || to > c.src_out) { frame_us } else { 0 };
            let len = (to - from + tail_pad).max(1);
            let d: Option<&mut dyn FaceDetector> = match det.as_mut() {
                Some(d) => Some(&mut **d),
                None => None,
            };
            let (plan, report) = yunxin_vision::face::mask_checked(&file, from, Some(len), &spec, d, &mut |plan, sink| draw_mosaic(&file, from, len, plan, sink, r), r)?;
            if pick.is_some() && report.masked == 0 {
                skipped.push(format!("{} 框的地方一帧都没挡上（框的那一刻跟这一段隔着换镜头），在这一段里再框一次", c.id));
                continue;
            }
            let base = still.map_or(from, |s| s.0);
            let to_time = |k: usize| if still.is_some() { c.start } else { yunxin_core::query::time_of_moment_ext(c, from + (k as f64 / plan.fps * 1e6).round() as Us) };
            let to_last = |k: usize| if still.is_some() { c.end() } else { to_time(k) };
            let cell = (plan.cell as f64 / plan.w.max(1) as f64).max(if kept.is_empty() { 0.0 } else { old.map_or(0.0, |m| m.cell) });
            let mut frames: Vec<Vec<MaskRegion>> = plan.regions.iter().map(|f| f.iter().map(|g| MaskRegion { x: g.x, y: g.y, w: g.w, h: g.h, oval: g.oval }).collect()).collect();
            let end = to.saturating_add(tail_pad).min(yunxin_core::secs(info.duration));
            let first = yunxin_core::still_frame(from, fps, Some(video_end));
            let manual_tail = info.video_end_guessed && !spec.faces && yunxin_core::secs((first + frames.len() as f64) / fps) < end;
            if still.is_none() && video_end > 0 && (end > video_end || manual_tail) {
                let needed = (yunxin_core::video_frame(end - 1, fps, c.source.duration()) - first + 1.0) as usize;
                let tail = if manual_tail {
                    frames.last()
                } else {
                    frames.get((yunxin_core::video_frame(video_end, fps, Some(video_end)) - first) as usize)
                }
                .ok_or_else(|| oops("打码没有读到视频尾帧，请检查素材"))?;
                let bytes = std::mem::size_of_val(tail) + std::mem::size_of_val(tail.as_slice());
                if needed.saturating_sub(frames.len()).saturating_mul(bytes) > 32 * 1024 * 1024 {
                    return Err(oops("声音比画面长太多，请先裁去没有画面的部分再打码"));
                }
                if needed > frames.len() {
                    frames.resize(needed, tail.clone());
                }
            }
            if let Some(f) = frames.first_mut() {
                f.extend(kept);
            }
            let picks = match still {
                Some(_) => frames.iter().flatten().filter(|g| !g.oval).map(|g| MaskPick { at: base, x: g.x, y: g.y, w: g.w, h: g.h }).collect(),
                None => spec.picks.iter().map(|q| MaskPick { at: q.at, x: q.x, y: q.y, w: q.w, h: q.h }).collect(),
            };
            let mask = FaceMask { from: base, fps: plan.fps, cell, frames, ok: report.ok, leaks: report.bad_times.iter().map(|t| base + t).collect(), faces: spec.faces, picks };
            let mut why = Vec::new();
            if !report.ok {
                leaks.push(json!({ "clip": c.id, "frames": report.bad, "times": mask.leaks.iter().map(|&m| if still.is_some() { c.start } else { yunxin_core::query::time_of_moment_ext(c, m) }).collect::<Vec<_>>() }));
                why.push(format!("{} 帧没打干净", report.bad.len()));
                skipped.push(format!("{} 有 {} 帧还认得出脸（第 {} 帧，片子 {}{}）", c.id, report.bad.len(), report.bad.iter().take(10).map(|k| k.to_string()).collect::<Vec<_>>().join("、"), if still.is_some() { fmt_time(c.start) } else { when(c, &mask.leaks) }, if report.bad.len() > 10 { " 等" } else { "" }));
            }
            for (q, pr) in spec.picks.iter().zip(&report.picks) {
                follows.push(json!({ "clip": c.id, "at": q.at, "from": pr.from.map(to_time), "to": pr.to.map(to_last), "lost": pr.lost.map(to_time) }));
                match (pr.from, pr.to, pr.lost) {
                    (None, _, _) | (_, None, _) => skipped.push(format!("{} 有一处框没跟到（框的那一刻跟这一段隔着换镜头），这一段没挡，在这一段里再框一次", c.id)),
                    (Some(a), Some(b), lost) => {
                        let (x, y) = (to_time(a), to_last(b));
                        spots.push(format!("{} 片子 {}–{}", c.id, fmt_time(x.min(y)), fmt_time(x.max(y))));
                        if let Some(k) = lost {
                            why.push("框跟丢了".into());
                            skipped.push(format!("{} 片子 {} 起框跟丢了（挡的地方停在最后看准的位置），在那里再框一次", c.id, fmt_time(to_time(k))));
                        }
                    }
                }
            }
            if !report.checked {
                unchecked += 1;
            }
            ops.push(Op::Set { clip: c.id.clone(), path: "/face_mask".into(), value: serde_json::to_value(&mask).unwrap_or_default() });
            if report.masked == 0 {
                none += 1;
                notes.push(if why.is_empty() { "人脸打码（无脸）".into() } else { why.join("，") });
            } else {
                done += 1;
                notes.push(if why.is_empty() { if spec.faces { "人脸打码".into() } else { "框选打码".into() } } else { why.join("，") });
            }
        }
        if !ops.is_empty() {
            self.apply_noted(&ops, &notes, if pick.is_some() { "框选打码" } else { "人脸打码" })?;
        }
        let ok = skipped.is_empty();
        let mut lines = vec![match (ok, pick.is_some()) {
            (true, false) => format!("打好了：{done} 段视频逐帧复查过，没有露脸的{}", if none > 0 { format!("（{none} 段没有脸）") } else { String::new() }),
            (true, true) => "框的地方挡好了".to_string(),
            (false, _) => format!("✗ 没打干净：{}", skipped.join("；")),
        }];
        if !ok && done > 0 {
            lines.push(format!("{done} 段视频已经打上码，上面点名的地方要人看一眼"));
        }
        if !spots.is_empty() {
            lines.push(format!("框的地方：挡了{}（镜头一换就停）。框得准不准电脑没法查，自己看一遍", spots.join("、")));
        }
        if unchecked > 0 {
            lines.push(format!("{unchecked} 段只挡了框，没有逐帧查脸：里面要是有人脸，用「挡人脸」"));
        }
        Ok(Reply::new(lines, json!({ "ok": ok, "masked": done, "noFaces": none, "leaks": leaks, "skipped": skipped, "picks": follows, "checked": unchecked == 0 })))
    }

    pub fn unmask(&mut self, clips: &[Id]) -> Result<Reply> {
        let ops: Vec<Op> = self.video_clips(clips)?.into_iter().filter(|(_, c)| c.face_mask.is_some()).map(|(_, c)| Op::Set { clip: c.id, path: "/face_mask".into(), value: Value::Null }).collect();
        if !ops.is_empty() {
            self.apply(&ops, "去掉打码")?;
        }
        Ok(Reply::new(vec![format!("去掉了 {} 段的打码", ops.len())], json!({})))
    }

    pub fn stabilise(&mut self, clip: &Id, level: Option<Level>, r: &Reporter) -> Result<Reply> {
        let c = yunxin_core::query::find_clip(self.project(), clip).ok_or_else(|| Error::not_found(format!("找不到片段 {clip}")))?.1.clone();
        let Source::Video { path, .. } = &c.source else { return Err(oops("只有视频能防抖")) };
        let Some(level) = level else {
            self.apply(&[Op::Set { clip: c.id.clone(), path: "/steady".into(), value: Value::Null }], "去掉防抖")?;
            return Ok(Reply::new(vec!["防抖去掉了".into()], json!({})));
        };
        let file = self.abs(path);
        let f = yunxin_vision::ffmpeg::facts(&file)?;
        let sp = yunxin_vision::steady::analyze(&file, c.src_in, Some(c.src_len()), level, r)?;
        let name = serde_json::to_value(level).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
        let s = Steady { level: name, from: c.src_in, fps: f.fps, zoom: sp.zoom, fix: sp.fix.iter().map(|x| [x.x, x.y, x.a]).collect() };
        let n = s.fix.len();
        self.apply_noted(&[Op::Set { clip: c.id.clone(), path: "/steady".into(), value: serde_json::to_value(&s).unwrap_or_default() }], &["防抖".into()], "防抖")?;
        Ok(Reply::new(vec![format!("防抖好了（{n} 帧，画面放大 {:.2} 倍盖住边）", s.zoom)], json!({ "frames": n, "zoom": s.zoom })))
    }

    pub fn smooth(&mut self, clip: &Id, flow: bool, r: &Reporter) -> Result<Reply> {
        let c = yunxin_core::query::find_clip(self.project(), clip).ok_or_else(|| Error::not_found(format!("找不到片段 {clip}")))?.1.clone();
        let Source::Video { path, .. } = &c.source else { return Err(oops("只有视频能补帧")) };
        let Speed::Constant(speed) = c.speed else { return Err(oops("曲线变速的片段先不补帧")) };
        let stem = path.rsplit('/').next().unwrap_or(path).rsplit_once('.').map_or(path.as_str(), |x| x.0).to_string();
        let rel = (1..).map(|n| format!("assets/云鑫/补帧-{stem}-{n}.mp4")).find(|r| !self.abs(r).exists()).unwrap_or_default();
        std::fs::create_dir_all(self.abs("assets/云鑫")).map_err(|e| io_err("建不了 assets/云鑫", e))?;
        let mode = if flow { yunxin_vision::interp::Smooth::Flow } else { yunxin_vision::interp::Smooth::Blend };
        yunxin_vision::interp::interpolate(&self.abs(path), c.src_in, c.src_len(), speed, mode, &self.abs(&rel), &yunxin_vision::interp::default_codec(), r)?;
        let source = Source::Video { path: rel.clone(), duration: Some(c.src_len()) };
        let keys: serde_json::Map<String, Value> = c
            .keyframes
            .iter()
            .map(|(p, ks)| {
                let shifted: Vec<_> = ks.iter().map(|k| yunxin_core::Keyframe { at: k.at - c.src_in, ..k.clone() }).collect();
                (serde_json::to_value(p).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(), serde_json::to_value(shifted).unwrap_or_default())
            })
            .collect();
        let mut ops = vec![Op::ReplaceSource { clip: c.id.clone(), source }];
        if !keys.is_empty() {
            ops.push(Op::Set { clip: c.id.clone(), path: "/keyframes".into(), value: Value::Object(keys) });
        }
        let mut history = crate::beat::meta(self.project(), "interpolated");
        if !history.is_object() { return Err(oops("补帧记录不完整，片段没动")); }
        let mut original = history.get(path).cloned().unwrap_or_else(|| json!({ "source": c.source, "from": 0 }));
        if !original.is_object() { return Err(oops("补帧记录不完整，片段没动")); }
        original["from"] = json!(original["from"].as_i64().unwrap_or(0).checked_add(c.src_in).ok_or_else(|| oops("补帧入点超出范围"))?);
        history[&rel] = original;
        ops.push(crate::beat::set_meta("interpolated", &history));
        self.apply_noted(&ops, &["补帧".into()], "补帧")?;
        Ok(Reply::new(vec![format!("补好了，片段 {} 换成了 {rel}（原文件没动）", c.id)], json!({ "file": rel })))
    }

    fn remove_smooth(&mut self, id: &Id) -> Result<()> {
        let c = crate::beat::clip_of(self.project(), id)?.1;
        let Source::Video { path, .. } = &c.source else { return Err(oops("只有视频能补帧")) };
        let history = crate::beat::meta(self.project(), "interpolated");
        let record = history.get(path).ok_or_else(|| oops("没找到这段补帧前的素材记录，片段没动"))?;
        let source: Source = serde_json::from_value(record["source"].clone()).map_err(|_| oops("补帧记录不完整，片段没动"))?;
        let Some(from) = record["from"].as_i64().filter(|x| *x >= 0 && c.src_out.checked_add(*x).is_some()) else { return Err(oops("补帧入点不对，片段没动")) };
        let Source::Video { path: orig, .. } = &source else { return Err(oops("原素材不是视频")) };
        if !self.abs(orig).is_file() { return Err(oops("补帧前的原素材找不到了，先重新链接素材")); }
        let orig = orig.clone();
        let mut ops = vec![Op::ReplaceSource { clip: id.clone(), source }];
        if from > 0 {
            if c.link.is_some() && self.project().tracks.iter().flat_map(|t| &t.clips).any(|x| x.id != c.id && x.link == c.link && x.source.path() == Some(orig.as_str())) {
                return Err(oops("原素材还有编组片段，先解除编组再关闭补帧"));
            }
            ops.push(Op::Slip { clip: id.clone(), by: from });
            let mut keys = c.keyframes.clone();
            for k in keys.values_mut().flatten() {
                k.at = k.at.checked_add(from).ok_or_else(|| oops("关键帧时间超出范围"))?;
            }
            if !keys.is_empty() { ops.push(Op::Set { clip: id.clone(), path: "/keyframes".into(), value: json!(keys) }); }
        }
        self.apply(&ops, "关闭补帧")?;
        Ok(())
    }

    pub fn separate(&mut self, clips: &[Id], vocals: bool, r: &Reporter) -> Result<Reply> {
        let model = self.config.separation_dir.clone().ok_or_else(|| oops("这台电脑上还没装人声分离的模型，先到模型管理里下载"))?;
        let sep = yunxin_vision::separate::Separator::new(&self.sherpa_bin("bin/sherpa-onnx-offline-source-separation")?, &model)?;
        let mut ops = Vec::new();
        let mut map: serde_json::Map<String, Value> = std::fs::read_to_string(self.dir.join(SEPARATED)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let p = self.project().clone();
        let mut separated = crate::beat::meta(&p, "separated");
        if !separated.is_object() { return Err(oops("人声分离记录不完整，片段没动")); }
        let mut taken: Vec<String> = Vec::new();
        let mut new_tracks: Vec<(Id, Vec<(Us, Us)>)> = Vec::new();
        let clips = separation_targets(&p, clips, &separated);
        for id in &clips {
            let (t, c) = yunxin_core::query::find_clip(&p, id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))?;
            let (orig, stream) = match &c.source {
                Source::Video { path, .. } => (self.ear(path), 0),
                Source::Audio { path, stream, .. } => (self.ear(path), stream.unwrap_or(0) as usize),
                _ => return Err(oops(format!("片段 {id} 没有声音"))),
            };
            if c.reverse {
                return Err(oops("倒放的片段先不分离"));
            }
            let key = yunxin_media::file_key(&self.abs(&orig)).map_err(|e| io_err("读不了素材", e))?;
            let dir_rel = format!("assets/云鑫/人声分离/{key}-{stream}-2");
            let pick = if vocals { "vocals.wav" } else { "accompaniment.wav" };
            if !self.abs(&format!("{dir_rel}/{pick}")).exists() {
                sep.split(&self.abs(&orig), stream, &self.abs(&dir_rel), 4, r)?;
            }
            let rel = format!("{dir_rel}/{pick}");
            for f in ["vocals.wav", "accompaniment.wav"] {
                map.insert(format!("{dir_rel}/{f}"), json!(orig));
            }
            let source = Source::Audio { path: rel.clone(), duration: self.source_of(&rel)?.duration(), stream: None };
            match &c.source {
                Source::Audio { .. } => {
                    let previous = &separated[c.id.as_str()];
                    let base = if previous["made"].as_str() == c.source.path() { previous["source"].clone() } else { json!(c.source) };
                    separated[c.id.as_str()] = json!({ "made": rel, "source": base });
                    ops.push(Op::ReplaceSource { clip: c.id.clone(), source });
                }
                _ => {
                    let record = &mut separated[id.as_str()];
                    let name = format!("{}（{}）", yunxin_core::query::display_name(c), if vocals { "人声" } else { "伴奏" });
                    if let Some(paired) = separated_audio(&p, c, record) {
                        record["made"] = json!(rel);
                        ops.push(Op::ReplaceSource { clip: paired.id.clone(), source });
                        ops.push(Op::Set { clip: paired.id.clone(), path: "/name".into(), value: json!(name) });
                        ops.push(Op::Set { clip: c.id.clone(), path: "/audio/volume".into(), value: json!(0.0) });
                        continue;
                    }
                    let span = (c.start, c.end());
                    let free = p.tracks.iter().find(|x| x.kind == TrackKind::Audio && !x.locked && x.clips.iter().all(|o| o.end() <= span.0 || o.start >= span.1)).map(|x| x.id.clone());
                    let track = match free {
                        Some(tid) => tid,
                        None => match new_tracks.iter_mut().find(|(_, used)| used.iter().all(|u| u.1 <= span.0 || u.0 >= span.1)) {
                            Some((tid, used)) => {
                                used.push(span);
                                tid.clone()
                            }
                            None => {
                                let tid = Id((1..).map(|n| format!("voice{n}")).find(|x| !taken.contains(x) && !p.id_taken(x)).unwrap_or_default());
                                taken.push(tid.0.clone());
                                ops.push(Op::AddTrack { kind: TrackKind::Audio, at: Some(0), name: if vocals { "人声".into() } else { "伴奏".into() }, id: Some(tid.clone()) });
                                new_tracks.push((tid.clone(), vec![span]));
                                tid
                            }
                        },
                    };
                    let end = source.duration().map_or(c.src_out, |d| c.src_out.min(d));
                    if end <= c.src_in {
                        return Err(oops(format!("片段 {id} 这一段没有声音")));
                    }
                    let mut a = Clip::new(Id::default(), source, c.start, c.src_in, end);
                    (a.speed, a.audio, a.keyframes) = (c.speed.clone(), c.audio.clone(), c.keyframes.clone());
                    a.name = name;
                    let base_aid = format!("{}-{}", c.id, if vocals { "vocals" } else { "music" });
                    let aid = Id(
                        std::iter::once(base_aid.clone())
                            .chain((2..).map(|n| format!("{base_aid}-{n}")))
                            .find(|x| !taken.contains(x) && !p.id_taken(x))
                            .unwrap_or_default(),
                    );
                    taken.push(aid.0.clone());
                    a.id = aid.clone();
                    *record = json!({ "made": rel, "source": c.source, "aid": aid, "volume": c.audio.volume });
                    let _ = t;
                    ops.push(Op::Set { clip: c.id.clone(), path: "/audio/volume".into(), value: json!(0.0) });
                    ops.push(Op::AddClip { track, clip: a });
                    ops.push(Op::Link { clips: vec![c.id.clone(), aid] });
                }
            }
        }
        ops.push(crate::beat::set_meta("separated", &separated));
        write_atomic(&self.dir.join(SEPARATED), Value::Object(map).to_string().as_bytes())?;
        let notes: Vec<String> = ops.iter().map(|_| if vocals { "只留人声".into() } else { "只留伴奏".into() }).collect();
        self.apply_noted(&ops, &notes, if vocals { "只留人声" } else { "只留伴奏" })?;
        Ok(Reply::new(vec![format!("{} 段{}", clips.len(), if vocals { "只留人声了（字幕还是按原声认）" } else { "只留伴奏了" })], json!({})))
    }
}

pub(crate) fn mask_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let ids: Vec<Id> = input.get("clips").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
    match input.get("kind").and_then(Value::as_str).unwrap_or("faces") {
        "faces" => s.mask_faces(&ids, r),
        "off" => s.unmask(&ids),
        "box" => {
            let id = ids.first().ok_or_else(|| oops("框选打码要给 clips：[那个视频片段]"))?.clone();
            let c = yunxin_core::query::find_clip(s.project(), &id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))?.1.clone();
            let n = |k: &str| input["box"].get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
            let (Some(x), Some(y), Some(w), Some(h)) = (n("x"), n("y"), n("w"), n("h")) else { return Err(oops("先在画面上拖一个框（box: {x, y, w, h}，画面比例 0–1）")) };
            if w < 0.005 || h < 0.005 {
                return Err(oops("框太小了，在画面上拖一个框"));
            }
            let at = input.get("at").and_then(Value::as_f64).map_or(c.src_in, yunxin_core::secs);
            let inside = |a: Us, b: Us| at >= a - 50_000 && at <= b + 50_000;
            let at = match c.source {
                Source::Freeze { at: still, .. } => (inside(still, still) || inside(c.src_in, c.src_out)).then_some(still),
                _ => inside(c.src_in, c.src_out).then_some(at),
            }
            .ok_or_else(|| oops("框的那一刻不在这个片段里，重新截一张"))?;
            let (x0, y0) = (x.max(0.0), y.max(0.0));
            s.mask_box(&id, Pick { at, x: x0, y: y0, w: (x + w).min(1.0) - x0, h: (y + h).min(1.0) - y0 }, r)
        }
        k => Err(oops(format!("kind 不认识：{k}"))),
    }
}

pub(crate) fn frame_action(s: &Session, input: &Value) -> Result<Reply> {
    use base64::Engine as _;
    let t = yunxin_core::secs(input.get("at").and_then(Value::as_f64).unwrap_or(0.0));
    let want: Vec<Id> = input.get("clips").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
    let p = s.project();
    let hit = p.tracks.iter().filter(|tr| tr.kind.is_visual() && !tr.hidden).flat_map(|tr| &tr.clips)
        .filter(|c| matches!(c.source, Source::Video { .. } | Source::Freeze { .. }) && !c.disabled && t >= c.start - 1_000 && t <= c.end() + 1_000)
        .min_by_key(|c| (!want.contains(&c.id), t < c.start || t >= c.end()))
        .ok_or_else(|| oops("播放头这里没有视频，挪到有视频的地方再点"))?;
    let (path, m) = match &hit.source {
        Source::Video { path, .. } => (path, hit.moment_at(t.clamp(hit.start, (hit.end() - 1).max(hit.start)))),
        Source::Freeze { path, at } => (path, *at),
        _ => return Err(oops("这段不是视频")),
    };
    let unscanned = || oops(format!("{} 打过码，这一刻没扫过脸，不给原图：先对这段重新「挡人脸」再截", hit.id));
    if hit.face_mask.as_ref().is_some_and(|f| f.faces) && yunxin_core::query::mask_regions(hit, m, false).is_none() {
        return Err(unscanned());
    }
    let file = s.abs(path);
    let src = yunxin_media::Source::open(&s.tools()?, &file).map_err(crate::session::media_err)?;
    let video = src.info().video.as_ref().ok_or_else(|| oops("这段不是视频"))?;
    let fps = src.fps();
    let duration = Some(yunxin_core::secs(src.video_duration()));
    let still = matches!(hit.source, Source::Freeze { .. });
    let frame = if still { still_of(src.info(), m).0 } else { yunxin_core::video_frame(m, fps, duration) };
    let seek = frame / fps;
    let shown = yunxin_core::secs(seek);
    let at = yunxin_core::to_secs(if still { m } else { shown.max(hit.src_in) });
    let canonical = file.canonicalize().map_err(|e| io_err("找不到素材", e))?;
    let same_file = |q: &str| {
        let candidate = s.abs(q);
        candidate == file || candidate.canonicalize().is_ok_and(|p| p == canonical)
    };
    let mut masks = Vec::new();
    let mut regions = Vec::new();
    for c in p.all_clips() {
        let Some(f) = &c.face_mask else { continue };
        let covered = match &c.source {
            Source::Video { path: q, .. } if same_file(q) => f.regions_for_frame(yunxin_core::video_frame(shown, f.fps, duration), duration, false),
            Source::Freeze { path: q, at } if same_file(q) && yunxin_core::still_frame(*at, fps, duration) == frame => yunxin_core::query::mask_regions(c, *at, false),
            _ => continue,
        };
        if covered.is_some() || c.id == hit.id {
            let planned = match c.source {
                Source::Freeze { at, .. } => yunxin_core::still_frame(at, f.fps, duration),
                _ => yunxin_core::video_frame(if c.id == hit.id { m } else { shown }, f.fps, duration),
            };
            if planned != frame || !yunxin_export::mask_rate_matches(video, f.fps) {
                return Err(oops(format!("{} 打码帧率与素材不一致，请重新扫描后再截图", c.id)));
            }
        }
        if let Some(boxes) = covered {
            regions.extend_from_slice(boxes);
            masks.push((&c.id, f));
        } else if c.id == hit.id && f.faces {
            return Err(unscanned());
        }
    }
    let (w, h) = video.display_size();
    let (w, h) = video.fit_within(720.min(w), 720.min(h));
    let raw = src.frame_at(seek, &yunxin_media::FrameOpts::rgba(w, h)).map_err(crate::session::media_err)?;
    let (image, masks) = if masks.is_empty() {
        (plain_frame(s, &raw)?, None)
    } else {
        (masked_frame(s, &raw, &masks, &regions)?, Some(regions))
    };
    Ok(Reply::new(
        vec![format!("{} 素材第 {at} 秒", hit.id)],
        json!({ "clip": hit.id, "at": at, "image": format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&image)), "masks": masks }),
    ))
}

fn plain_frame(s: &Session, raw: &yunxin_media::Frame) -> Result<Vec<u8>> {
    encode_frame(s, &raw.data, raw.width, raw.height)
}

fn masked_frame(s: &Session, raw: &yunxin_media::Frame, masks: &[(&Id, &FaceMask)], regions: &[MaskRegion]) -> Result<Vec<u8>> {
    let (w, h) = (raw.width, raw.height);
    let cell = masks.iter().map(|(_, f)| f.cell).fold(0.0, f64::max) as f32 * w as f32;
    let gpu = yunxin_render::Gpu::new().map_err(|e| oops(format!("显卡用不了：{e}")))?;
    let px = crate::out::mosaic_rgba(&gpu, &mut yunxin_render::Compositor::new(&gpu), &raw.data, (w, h), regions, cell)?;
    let faced: Vec<String> = masks.iter().filter(|(_, f)| f.faces).map(|(id, _)| id.to_string()).collect();
    if !faced.is_empty() {
        let who = faced.join("、");
        let mut det = crate::out::detector_of(&s.config).map_err(|e| oops(format!("{who} 打过码，截图要用人脸模型再查一遍，现在用不了（{e}），不给图")))?;
        if !yunxin_vision::face::faces_in(&px, w as usize, h as usize, &mut *det)?.is_empty() {
            return Err(oops(format!("截出来的画面里还能认出脸，不给图：先对 {who} 重新扫描人脸打码")));
        }
    }
    encode_frame(s, &px, w, h)
}

fn encode_frame(s: &Session, px: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut enc = std::process::Command::new(&s.tools()?.ffmpeg)
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", "-c:v", "mjpeg", "-q:v", "4", "-f", "image2pipe", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| io_err("ffmpeg 跑不起来", e))?;
    let mut input = enc.stdin.take();
    let fed = std::thread::scope(|sc| {
        let feed = sc.spawn(|| input.take().map(|mut i| std::io::Write::write_all(&mut i, px)));
        let got = enc.wait_with_output();
        (feed.join().ok().flatten(), got)
    });
    match fed {
        (Some(Ok(())), Ok(o)) if o.status.success() && !o.stdout.is_empty() => Ok(o.stdout),
        _ => Err(oops("画面存不成图")),
    }
}

pub const SMOOTH: [(&str, &str, bool); 3] = [("blend", "帧融合", false), ("flow", "光流", true), ("off", "关闭补帧", false)];

pub(crate) fn motion_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let clip = Id::from(input.get("clip").and_then(Value::as_str).ok_or_else(|| oops("clip 要填视频片段"))?);
    let mut lines = Vec::new();
    if let Some(c) = input.get("curve").and_then(Value::as_array) {
        let mut pts: Vec<[f64; 2]> = serde_json::from_value(Value::Array(c.clone())).map_err(|_| oops("curve 写成 [[0, 1], [0.5, 4], [1, 1]]"))?;
        let speed = if pts.is_empty() {
            Speed::Constant(1.0)
        } else {
            pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let normalized = yunxin_core::speed::normalize_curve(&pts)?;
            if !normalized.windows(pts.len()).any(|points| points == pts) {
                return Err(oops("curve 变速点位置重复或太近，拉开间距再试，端点直接用 0 或 1"));
            }
            Speed::Curve(pts)
        };
        s.apply_noted(&[Op::SetSpeed { clip: clip.clone(), speed, ripple: true }], &["曲线变速".into()], "曲线变速")?;
        lines.push("曲线变速改好了".to_string());
    }
    match input.get("steady").and_then(Value::as_str) {
        None => {}
        Some("off") => lines.extend(s.stabilise(&clip, None, r)?.lines),
        Some(l) => {
            let level: Level = serde_json::from_value(json!(l)).map_err(|_| oops("steady 是 least / normal / most / off"))?;
            lines.extend(s.stabilise(&clip, Some(level), r)?.lines);
        }
    }
    if let Some(m) = input.get("smooth").and_then(Value::as_str) {
        let flow = SMOOTH.iter().find(|x| x.0 == m).map(|x| x.2).ok_or_else(|| oops(format!("smooth 不认得 {m}，能选：{}", SMOOTH.map(|x| format!("{}（{}）", x.0, x.1)).join("、"))))?;
        let masked = yunxin_core::query::find_clip(s.project(), &clip).is_some_and(|(_, c)| c.face_mask.as_ref().is_some_and(|f| f.faces));
        if m == "off" {
            s.remove_smooth(&clip)?;
            lines.push("补帧已关闭，换回了原视频".into());
        } else {
            lines.extend(s.smooth(&clip, flow, r)?.lines);
        }
        if masked {
            lines.push("这段打过码：画面换了，旧的打码不作数，要重新「挡人脸」；不重打，认得出脸的片子导不出去".into());
        }
    }
    if lines.is_empty() {
        return Err(oops("curve、smooth、steady 至少给一个"));
    }
    Ok(Reply::new(lines, json!({})))
}

pub(crate) fn voice_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let ids: Vec<Id> = input.get("clips").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
    if ids.is_empty() {
        return Err(oops("clips 要填声音或视频片段"));
    }
    let mode = input.get("mode").and_then(Value::as_str).unwrap_or("");
    let records = (mode == "off").then(|| crate::beat::meta(s.project(), "separated")).unwrap_or_default();
    let ids = if mode == "off" { separation_targets(s.project(), &ids, &records) } else { ids };
    let set = |path: &str, value: Value| ids.iter().map(|c| Op::Set { clip: c.clone(), path: path.into(), value: value.clone() }).collect::<Vec<Op>>();
    let ops: Vec<Op> = match mode {
        "vocals" | "accompaniment" => return s.separate(&ids, mode == "vocals", r),
        "denoise" => set("/audio/denoise", json!(true)),
        "off" => {
            let mut ops = [set("/audio/denoise", json!(false)), set("/audio/voice", Value::Null)].concat();
            for id in &ids {
                let c = crate::beat::clip_of(s.project(), id)?.1;
                let rec = &records[id.as_str()];
                match &c.source {
                    Source::Audio { path, .. } if rec["made"].as_str() == Some(path) => {
                        let original: Source = serde_json::from_value(rec["source"].clone()).map_err(|_| oops("人声分离记录不完整，片段没动"))?;
                        if !matches!(original, Source::Audio { .. }) || !original.path().is_some_and(|f| s.abs(f).is_file()) {
                            return Err(oops("原声文件找不到了，片段没动"));
                        }
                        ops.push(Op::ReplaceSource { clip: id.clone(), source: original });
                    }
                    Source::Video { .. } => {
                        let Some(paired) = separated_audio(s.project(), c, rec) else { continue };
                        let aid = paired.id.clone();
                        ops.push(Op::Unlink { clips: vec![aid.clone()] });
                        ops.push(Op::Delete { clips: vec![aid], ripple: false });
                        ops.push(Op::Set { clip: id.clone(), path: "/audio/volume".into(), value: rec["volume"].clone() });
                    }
                    _ => {}
                }
            }
            ops
        },
        v if yunxin_core::fields::VOICES.contains(&v) => set("/audio/voice", json!(v)),
        "enhance" => return s.voice_enhance(&ids, 100, false),
        other => return Err(oops(format!("mode 不认识：{other}"))),
    };
    s.apply(&ops, if mode == "off" { "还原原声" } else { "声音处理" })?;
    Ok(Reply::new(vec![format!("{} 段改好了，预览混好就能听到，导出也一样", ids.len())], json!({})))
}
