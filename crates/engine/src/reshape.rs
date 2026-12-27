
use crate::session::{io_err, oops, write_atomic, Reply, Session};
use serde_json::{json, Value};
use std::hash::{Hash, Hasher};
use yunxin_core::faces::{FacePoints, FACES_DIR};
use yunxin_core::{Clip, EffectRef, Error, Id, Op, Reporter, Result, Source, TrackKind, Us, SECOND};
use yunxin_vision::face::mesh::MeshDetector;
use yunxin_vision::face::points::{track_points, PointDetector};

const TASK: &str = "美型";
pub const NO_MESH: &str = "这台电脑上还没装人脸关键点模型（478 点），先到模型管理里下载";

fn needs_mesh(c: &Clip) -> bool {
    yunxin_render::face::Look::of(&c.visual.effects).is_some_and(|l| l.needs_mesh())
}

fn newest(dir: &std::path::Path, key: &str) -> Option<(String, FacePoints)> {
    let mut v: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(dir.join(FACES_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            (name.starts_with(&format!("{key}-")) && name.ends_with(".json")).then(|| (e.metadata().and_then(|m| m.modified()).ok().unwrap_or(std::time::UNIX_EPOCH), name))
        })
        .collect();
    v.sort();
    let (_, name) = v.pop()?;
    let rel = format!("{FACES_DIR}/{name}");
    Some((rel.clone(), FacePoints::parse(&std::fs::read_to_string(dir.join(&rel)).ok()?)?))
}

fn default_reshape() -> EffectRef {
    let params = yunxin_core::fields::EFFECTS.iter().find(|e| e.0 == "reshape").map(|e| e.2.iter().map(|p| (p.0.to_string(), p.4)).collect()).unwrap_or_default();
    EffectRef { name: "reshape".into(), params }
}

impl Session {
    fn reshape_targets(&self, ids: &[Id]) -> Result<Vec<Clip>> {
        let p = self.project();
        if ids.is_empty() {
            return Ok(p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.locked).flat_map(|t| t.clips.iter()).filter(|c| matches!(c.source, Source::Video { .. })).cloned().collect());
        }
        ids.iter()
            .map(|id| {
                let c = yunxin_core::query::find_clip(p, id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))?.1;
                match c.source {
                    Source::Video { .. } => Ok(c.clone()),
                    _ => Err(oops(format!("{} 不是视频，美型现在只做视频", yunxin_core::query::display_name(c)))),
                }
            })
            .collect()
    }

    fn reshape_span(&self, c: &Clip, frame: Us) -> (Us, Us) {
        let rate = c.src_len() as f64 / c.len().max(1) as f64;
        let head = c.transition.as_ref().map_or(0, |t| (t.duration as f64 / 2.0 * rate) as Us);
        let next = self.project().tracks.iter().flat_map(|t| t.clips.iter()).find(|n| n.start == c.end() && n.transition.is_some() && n.id != c.id);
        let tail = next.and_then(|n| n.transition.as_ref()).map_or(0, |t| (t.duration as f64 / 2.0 * rate) as Us);
        let to = c.src_out + tail + frame;
        ((c.src_in - head - frame).max(0), c.source.duration().map_or(to, |d| to.min(d)))
    }

    pub fn reshape(&mut self, ids: &[Id], r: &Reporter) -> Result<Reply> {
        let targets = self.reshape_targets(ids)?;
        if targets.is_empty() {
            return Err(oops("片子里没有视频，美型现在只做视频"));
        }
        let mut mesh = self.face_mesh()?;
        if let (None, Some(c)) = (&mesh, targets.iter().find(|c| needs_mesh(c))) {
            return Err(oops(format!("「{}」开了下颌、下巴、瘦鼻或美颜的眼、嘴、妆这些，要 478 点人脸关键点。{NO_MESH}", yunxin_core::query::display_name(c))));
        }
        let mut det = self.yunet()?;
        self.reshape_with(&targets, &mut det, mesh.as_mut().map(|m| m as &mut dyn MeshDetector), true, r)
    }

    pub fn face(&mut self, ids: &[Id], r: &Reporter) -> Result<Reply> {
        let targets = self.reshape_targets(ids)?;
        if targets.is_empty() {
            return Err(oops("片子里没有视频，识别人脸现在只做视频"));
        }
        let mut mesh = self.face_mesh()?.ok_or_else(|| oops(NO_MESH))?;
        let mut det = self.yunet()?;
        self.reshape_with(&targets, &mut det, Some(&mut mesh), false, r)
    }

    pub fn reshape_with(&mut self, targets: &[Clip], det: &mut dyn PointDetector, mut mesh: Option<&mut dyn MeshDetector>, turn_on: bool, r: &Reporter) -> Result<Reply> {
        let task = if turn_on { TASK } else { "识别人脸" };
        let mut by_file: Vec<(String, Vec<&Clip>)> = Vec::new();
        for c in targets {
            let path = c.source.path().unwrap_or_default().to_string();
            match by_file.iter_mut().find(|(p, _)| *p == path) {
                Some((_, v)) => v.push(c),
                None => by_file.push((path, vec![c])),
            }
        }
        let started = std::time::Instant::now();
        let (mut ops, mut fresh, mut frames) = (Vec::new(), 0 as Us, 0usize);
        let mut none: Vec<String> = Vec::new();
        for (i, (path, clips)) in by_file.iter().enumerate() {
            r.check()?;
            let file = self.abs(path);
            let facts = yunxin_vision::ffmpeg::facts(&file)?;
            let frame = (SECOND as f64 / facts.fps.max(1.0)).ceil() as Us;
            let key = yunxin_media::file_key(&file).map_err(|e| io_err(format!("读不了 {path}"), e))?;
            let (old, mut pts) = newest(&self.dir, &key).map_or((None, FacePoints::default()), |(rel, p)| (Some(rel), p));
            if mesh.is_some() {
                pts.spans.retain(|s| s.mesh);
            }
            let mut todo: Vec<(Us, Us)> = clips.iter().flat_map(|c| {
                let (a, b) = self.reshape_span(c, frame);
                pts.missing(a, b, frame)
            }).collect();
            todo.sort_unstable();
            let mut merged: Vec<(Us, Us)> = Vec::new();
            for (a, b) in todo {
                match merged.last_mut() {
                    Some(l) if a <= l.1 => l.1 = l.1.max(b),
                    _ => merged.push((a, b)),
                }
            }
            for &(a, b) in &merged {
                r.report(task, i as u64, by_file.len() as u64, &format!("{path} 找脸上的点"));
                let span = track_points(&file, a, b - a, det, mesh.as_deref_mut().map(|m| m as &mut dyn MeshDetector), r)?;
                frames += span.count;
                fresh += b - a;
                pts.spans.push(span);
            }
            let rel = if merged.is_empty() && old.is_some() {
                old.unwrap_or_default()
            } else {
                let text = serde_json::to_string(&pts).map_err(|e| oops(format!("人脸关键点存不了：{e}")))?;
                let mut h = std::collections::hash_map::DefaultHasher::new();
                text.hash(&mut h);
                let rel = format!("{FACES_DIR}/{key}-{:016x}.json", h.finish());
                write_atomic(&self.abs(&rel), text.as_bytes())?;
                rel
            };
            for c in clips {
                let (a, b) = (c.src_in, c.src_out);
                let seen = (0..).map(|k| a + k * frame).take_while(|&m| m < b).any(|m| pts.at(m).iter().any(|f| f.weight > 0.3));
                if !seen {
                    none.push(yunxin_core::query::display_name(c));
                }
                if c.face_points.as_deref() != Some(rel.as_str()) {
                    ops.push(Op::Set { clip: c.id.clone(), path: "/face_points".into(), value: json!(rel) });
                }
                if turn_on && !c.visual.effects.iter().any(|e| e.name == "reshape") {
                    let mut fx = c.visual.effects.clone();
                    fx.push(default_reshape());
                    ops.push(Op::Set { clip: c.id.clone(), path: "/visual/effects".into(), value: serde_json::to_value(&fx).unwrap_or_default() });
                }
            }
        }
        if !ops.is_empty() {
            let notes = vec![task.to_string(); ops.len()];
            self.apply_noted(&ops, &notes, task)?;
        }
        let secs = fresh as f64 / SECOND as f64;
        let fps = frames as f64 / started.elapsed().as_secs_f64().max(1e-3);
        let dense = mesh.is_some();
        let mut lines = vec![match (turn_on, dense) {
            (true, true) => format!("美型开好了 {} 段：瘦脸、大眼、下颌、下巴、瘦鼻在「画面 → 美颜 → 美型」里调，美颜的眼、嘴、妆也能用了，拖滑块马上看得到，不用重新识别", targets.len()),
            (true, false) => format!("美型开好了 {} 段：瘦脸、大眼在「画面 → 美颜 → 美型」里调，拖滑块马上看得到，不用重新识别（没装 478 点人脸关键点模型：下颌、下巴、瘦鼻和美颜的眼、嘴、妆要装了才有）", targets.len()),
            _ => format!("人脸识别好了 {} 段（478 点）：美颜、美型的滑块拖了马上看得到，不用重新识别", targets.len()),
        }];
        if !none.is_empty() {
            lines.insert(0, format!("✗ 这几段没找到正脸，美型对它们不起作用：{}", none.join("、")));
        }
        if fresh > 0 {
            lines.push(format!("这次新识别了 {secs:.1} 秒画面（每秒 {fps:.0} 帧）"));
        } else {
            lines.push("用的是之前识别好的人脸".into());
        }
        lines.push("侧脸、出画面的地方自动慢慢不变形；片段拉长了再点一次，只补多出来的那截".into());
        let clips: Vec<&Id> = targets.iter().map(|c| &c.id).collect();
        Ok(Reply::new(lines, json!({ "clips": clips, "noFace": none, "computed": secs, "frames": frames, "fps": fps, "mesh": dense })))
    }

    pub fn reshape_off(&mut self, ids: &[Id]) -> Result<Reply> {
        let ops: Vec<Op> = self
            .project()
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| (ids.is_empty() || ids.contains(&c.id)) && c.visual.effects.iter().any(|e| e.name == "reshape"))
            .map(|c| Op::Set { clip: c.id.clone(), path: "/visual/effects".into(), value: serde_json::to_value(c.visual.effects.iter().filter(|e| e.name != "reshape").collect::<Vec<_>>()).unwrap_or_default() })
            .collect();
        if !ops.is_empty() {
            self.apply(&ops, "关掉美型")?;
        }
        Ok(Reply::new(vec![if ops.is_empty() { "没有开着美型的片段".into() } else { format!("关掉了 {} 段的美型", ops.len()) }], json!({ "clips": ops.len() })))
    }
}

fn clip_ids(input: &Value) -> Vec<Id> {
    input.get("clips").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect()
}

pub(crate) fn reshape_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let ids = clip_ids(input);
    if input.get("off").and_then(Value::as_bool).unwrap_or(false) {
        s.reshape_off(&ids)
    } else {
        s.reshape(&ids, r)
    }
}

pub(crate) fn face_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    s.face(&clip_ids(input), r)
}
