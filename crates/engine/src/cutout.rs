
use crate::session::{io_err, oops, Reply, Session};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::io::Read;
use std::path::{Path, PathBuf};
use yunxin_core::{Clip, EffectRef, Error, Id, MattePart, Op, Reporter, Result, Source, TrackKind, Us, SECOND};
use yunxin_vision::matte::{matte_still, matte_video, work_size, MatteModel, Modnet};

pub(crate) const DIR: &str = ".yunxin/matte";
pub(crate) const STILL: (Us, Us) = (-(1 << 60), 1 << 60);
const TASK: &str = "智能抠像";

pub const NO_MODEL: &str = "这台电脑上还没装人像抠图模型，先到模型管理里下载";

fn optional_model(portrait: &Path, mode: u64) -> Result<Vec<u8>> {
    let (name, size, sha) = match mode {
        2 => ("subject.onnx", 98_484_532, "eff9216bb2f9d3f023d9c2b7196845a7485739ab1f231593633e4d2344ffc516"),
        4 => ("refine.onnx", 103_885_865, "bf28d2e0be2c073286e88d60ad649d7123da2749a2d99133fd1098d5887e0225"),
        _ => return Ok(Vec::new()),
    };
    let path = portrait.with_file_name(name);
    if !path.is_file() {
        return Err(oops(format!("这个模式需要本机额外模型 {name}，请放在人像抠图模型 portrait.onnx 旁边")));
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|e| io_err(format!("打不开 {name}"), e))?;
    file.take(size + 1).read_to_end(&mut bytes).map_err(|e| io_err(format!("读不了 {name}"), e))?;
    let mut actual = String::with_capacity(64);
    for byte in Sha256::digest(&bytes) {
        write!(actual, "{byte:02x}").expect("写入字符串");
    }
    if bytes.len() as u64 != size || actual != sha {
        return Err(oops(format!("模型 {name} 校验没通过，请检查文件是否完整、版本是否正确")));
    }
    Ok(bytes)
}

fn enable(c: &Clip, mode: u64, ops: &mut Vec<Op>) {
    let mut fx = c.visual.effects.clone();
    if let Some(e) = fx.iter_mut().find(|e| e.name == "cutout") {
        e.params.insert("mode".into(), mode as f64);
    } else {
        fx.push(EffectRef { name: "cutout".into(), params: [("softness".into(), f64::from(yunxin_render::CUTOUT_SOFTNESS)), ("mode".into(), mode as f64)].into() });
    }
    if fx != c.visual.effects {
        ops.push(Op::Set { clip: c.id.clone(), path: "/visual/effects".into(), value: json!(fx) });
    }
}

fn parts_in(dir: &Path, rel_dir: &str) -> Vec<MattePart> {
    let mut v: Vec<MattePart> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (a, b) = name.strip_suffix(".mp4")?.split_once('-')?;
            Some(MattePart { from: a.parse().ok()?, to: b.parse().ok()?, file: format!("{rel_dir}/{name}") })
        })
        .filter(|p| p.from < p.to)
        .collect();
    v.sort_by_key(|p| (p.from, std::cmp::Reverse(p.to)));
    v
}

fn gaps(from: Us, to: Us, have: &[MattePart], frame: Us) -> Vec<(Us, Us)> {
    let mut out = Vec::new();
    let mut at = from;
    for p in have.iter().filter(|p| p.to > from && p.from < to) {
        if p.from > at {
            out.push((at, p.from));
        }
        at = at.max(p.to);
    }
    if at < to {
        out.push((at, to));
    }
    out.retain(|(a, b)| b - a >= frame);
    out
}

fn cover(from: Us, to: Us, have: &[MattePart]) -> Vec<MattePart> {
    let mut out: Vec<MattePart> = Vec::new();
    let mut at = from;
    while at < to {
        let Some(p) = have.iter().filter(|p| p.from <= at && p.to > at).max_by_key(|p| p.to) else {
            match have.iter().filter(|p| p.from > at && p.from < to).min_by_key(|p| p.from) {
                Some(n) => {
                    at = n.from;
                    continue;
                }
                None => break,
            }
        };
        out.push(p.clone());
        at = p.to;
    }
    out
}

impl Session {
    pub(crate) fn matting(&self) -> Result<(PathBuf, PathBuf)> {
        let model = self.config.matting_model.clone().filter(|m| m.is_file()).ok_or_else(|| oops(NO_MODEL))?;
        let root = self.config.speech_dir.as_ref().ok_or_else(|| oops("这台电脑还没装语音识别程序包，智能抠像、人脸打码都要用它，先到模型管理里下载"))?;
        let lib = crate::eyes::first_in(&root.join("程序")).join(if cfg!(target_os = "macos") { "lib/libonnxruntime.dylib" } else { "lib/libonnxruntime.so" });
        Ok((model, lib))
    }

    fn cutout_targets(&self, ids: &[Id]) -> Result<Vec<Clip>> {
        let p = self.project();
        if ids.is_empty() {
            return Ok(p.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| t.clips.iter()).filter(|c| matches!(c.source, Source::Video { .. } | Source::Image { .. })).cloned().collect());
        }
        ids.iter()
            .map(|id| {
                let c = yunxin_core::query::find_clip(p, id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))?.1;
                match c.source {
                    Source::Video { .. } | Source::Image { .. } => Ok(c.clone()),
                    _ => Err(oops(format!("{} 不是视频或图片，智能抠像只抠视频和图片", yunxin_core::query::display_name(c)))),
                }
            })
            .collect()
    }

    fn cutout_span(&self, c: &Clip, frame: Us, duration: Option<Us>) -> (Us, Us) {
        let rate = c.src_len() as f64 / c.len().max(1) as f64;
        let head = c.transition.as_ref().map_or(0, |t| (t.duration as f64 / 2.0 * rate) as Us);
        let next = self.project().tracks.iter().flat_map(|t| t.clips.iter()).find(|n| n.start == c.end() && n.transition.is_some() && n.id != c.id);
        let tail = next.and_then(|n| n.transition.as_ref()).map_or(0, |t| (t.duration as f64 / 2.0 * rate) as Us);
        let to = c.src_out + tail + frame;
        ((c.src_in - head - frame).max(0), duration.map_or(to, |d| to.min(d)))
    }

    pub fn cutout(&mut self, ids: &[Id], r: &Reporter) -> Result<Reply> {
        self.cutout_mode(ids, 1, r)
    }

    fn cutout_mode(&mut self, ids: &[Id], mode: u64, r: &Reporter) -> Result<Reply> {
        if self.config.customer && matches!(mode, 2 | 4) {
            return Err(oops("当前版本不支持该抠像模式，请使用快速人像、人像细节或色度抠像"));
        }
        let targets = self.cutout_targets(ids)?;
        if targets.is_empty() {
            return Err(oops("片子里没有视频和图片，没东西可抠"));
        }
        r.check()?;
        if mode == 3 {
            let mut ops = Vec::new();
            for c in &targets {
                if !c.matte.is_empty() {
                    ops.push(Op::Set { clip: c.id.clone(), path: "/matte".into(), value: json!([]) });
                }
                enable(c, mode, &mut ops);
            }
            if !ops.is_empty() {
                self.apply(&ops, TASK)?;
            }
            let clips: Vec<&Id> = targets.iter().map(|c| &c.id).collect();
            return Ok(Reply::new(vec![format!("已给 {} 段开启色度抠像，可以选择背景颜色", clips.len())],
                json!({"clips": clips, "mode":mode, "computed":0, "reused":0, "frames":0, "fps":0})));
        }
        let (portrait, lib) = self.matting()?;
        let extra = optional_model(&portrait, mode)?;
        let model = match mode {
            0 | 1 => MatteModel::Portrait(&portrait),
            2 => MatteModel::Subject(&extra),
            4 => MatteModel::Refined(&portrait, &extra),
            _ => return Err(oops("抠像模式要填 0 到 4 的整数")),
        };
        struct Job {
            clip: Clip,
            file: PathBuf,
            facts: yunxin_vision::ffmpeg::Facts,
            rel_dir: String,
            span: (Us, Us),
            todo: Vec<(Us, Us)>,
            still: bool,
        }
        let mut jobs = Vec::new();
        for c in targets {
            let (path, duration, still) = match &c.source {
                Source::Video { path, duration } => (path, *duration, false),
                Source::Image { path } => (path, None, true),
                _ => continue,
            };
            let file = self.abs(path);
            let facts = yunxin_vision::ffmpeg::facts(&file)?;
            let frame = (SECOND as f64 / facts.fps.max(1.0)).ceil() as Us;
            let key = yunxin_media::file_key(&file).map_err(|e| io_err(format!("读不了 {path}"), e))?;
            let rel_dir = if mode == 1 { format!("{DIR}/{key}") } else { format!("{DIR}/{key}/mode-{mode}") };
            let (span, todo) = if still {
                (STILL, if self.abs(&format!("{rel_dir}/still.png")).is_file() { vec![] } else { vec![STILL] })
            } else {
                let span = self.cutout_span(&c, frame, duration);
                (span, gaps(span.0, span.1, &parts_in(&self.abs(&rel_dir), &rel_dir), frame))
            };
            jobs.push(Job { clip: c, file, facts, rel_dir, span, todo, still });
        }
        let frames = |j: &Job, (a, b): (Us, Us)| if j.still { 1 } else { ((b - a) as f64 / SECOND as f64 * j.facts.fps).round() as u64 };
        let total: u64 = jobs.iter().flat_map(|j| j.todo.iter().map(move |&t| frames(j, t))).sum();
        let (mut done, mut fresh) = (0u64, 0 as Us);
        let started = std::time::Instant::now();
        let mut nets: Vec<((u32, u32), Modnet)> = Vec::new();
        r.report(TASK, 0, total.max(1), "准备模型");
        for j in &jobs {
            for &(a, b) in &j.todo {
                r.check()?;
                let size = match mode {
                    0 => {
                        let (w, h) = work_size(j.facts.w, j.facts.h);
                        (w.div_ceil(64) * 32, h.div_ceil(64) * 32)
                    }
                    2 => (512, 512),
                    _ => work_size(j.facts.w, j.facts.h),
                };
                let i = match nets.iter().position(|(s, _)| *s == size) {
                    Some(i) => i,
                    None => {
                        nets.push((size, Modnet::with_model(model, &lib, size, true)?));
                        nets.len() - 1
                    }
                };
                let dir = self.abs(&j.rel_dir);
                std::fs::create_dir_all(&dir).map_err(|e| io_err("建不了遮罩文件夹", e))?;
                let name = yunxin_core::query::display_name(&j.clip);
                if j.still {
                    matte_still(&mut nets[i].1, &j.file, &dir.join("still.png"))?;
                    done += 1;
                    r.report(TASK, done.min(total), total.max(1), &name);
                    continue;
                }
                let base = done;
                let n = matte_video(&mut nets[i].1, &j.file, &j.facts, (a, b), &dir.join(format!("{a}-{b}.mp4")), r, &mut |k| r.report(TASK, (base + k as u64).min(total), total.max(1), &name))?;
                done += n as u64;
                fresh += b - a;
            }
        }
        r.report(TASK, total.max(1), total.max(1), "");
        r.check()?;
        let mut ops = Vec::new();
        let mut reused: Us = 0;
        for j in &jobs {
            if j.still {
                let parts = vec![MattePart { from: STILL.0, to: STILL.1, file: format!("{}/still.png", j.rel_dir) }];
                if parts != j.clip.matte {
                    ops.push(Op::Set { clip: j.clip.id.clone(), path: "/matte".into(), value: serde_json::to_value(&parts).unwrap_or_default() });
                }
            }
            let have = if j.still { vec![] } else { parts_in(&self.abs(&j.rel_dir), &j.rel_dir) };
            let parts = cover(j.span.0, j.span.1, &have);
            reused += if j.still { 0 } else { parts.iter().map(|p| p.to.min(j.span.1) - p.from.max(j.span.0)).sum::<Us>() - j.todo.iter().map(|(a, b)| b - a).sum::<Us>() };
            if !j.still && parts != j.clip.matte {
                ops.push(Op::Set { clip: j.clip.id.clone(), path: "/matte".into(), value: serde_json::to_value(&parts).unwrap_or_default() });
            }
            enable(&j.clip, mode, &mut ops);
        }
        if !ops.is_empty() {
            let notes = vec![TASK.to_string(); ops.len()];
            self.apply_noted(&ops, &notes, TASK)?;
        }
        let secs = |t: Us| t as f64 / SECOND as f64;
        let took = started.elapsed().as_secs_f64();
        let fps = if done > 0 { done as f64 / took.max(1e-3) } else { 0.0 };
        let mut lines = vec![format!("抠好了 {} 段：主体留下，背景透明了。下面垫一层画面或颜色就能换背景", jobs.len())];
        if fresh > 0 {
            lines.push(format!("这次新算了 {:.1} 秒画面（每秒 {fps:.0} 帧）", secs(fresh)));
        }
        if reused > 0 {
            lines.push(format!("{:.1} 秒用的是之前算好的", secs(reused.max(0))));
        }
        lines.push("边缘柔和在「画面 → 抠像 → 智能抠像」里调；片段拉长了再点一次，只补多出来的那截".into());
        let clips: Vec<&Id> = jobs.iter().map(|j| &j.clip.id).collect();
        Ok(Reply::new(lines, json!({ "clips": clips, "mode": mode, "computed": secs(fresh), "reused": secs(reused.max(0)), "frames": done, "fps": fps })))
    }

    pub fn cutout_off(&mut self, ids: &[Id]) -> Result<Reply> {
        let p = self.project();
        let mut ops = Vec::new();
        for t in &p.tracks {
            for c in t.clips.iter().filter(|c| ids.is_empty() || ids.contains(&c.id)) {
                if c.visual.effects.iter().any(|e| e.name == "cutout") {
                    let fx: Vec<&EffectRef> = c.visual.effects.iter().filter(|e| e.name != "cutout").collect();
                    ops.push(Op::Set { clip: c.id.clone(), path: "/visual/effects".into(), value: serde_json::to_value(fx).unwrap_or_default() });
                }
                if !c.matte.is_empty() {
                    ops.push(Op::Set { clip: c.id.clone(), path: "/matte".into(), value: json!([]) });
                }
            }
        }
        let n = ops.iter().filter_map(|o| if let Op::Set { clip, .. } = o { Some(clip) } else { None }).collect::<std::collections::HashSet<_>>().len();
        if !ops.is_empty() {
            self.apply(&ops, "关掉智能抠像")?;
        }
        Ok(Reply::new(vec![if n > 0 { format!("关掉了 {n} 段的智能抠像") } else { "没有开着智能抠像的片段".into() }], json!({ "clips": n })))
    }
}

pub(crate) fn cutout_action(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let ids: Vec<Id> = input.get("clips").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
    if input.get("off").and_then(Value::as_bool).unwrap_or(false) {
        s.cutout_off(&ids)
    } else {
        s.cutout_mode(&ids, input.get("mode").and_then(Value::as_u64).unwrap_or(1), r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(from: Us, to: Us) -> MattePart {
        MattePart { from, to, file: format!("m/{from}-{to}.mp4") }
    }

    #[test]
    fn only_the_missing_bits_are_computed() {
        let have = vec![part(0, 10), part(20, 30)];
        assert_eq!(gaps(5, 25, &have, 1), vec![(10, 20)]);
        assert_eq!(gaps(0, 10, &have, 1), vec![], "裁短了：不用算");
        assert_eq!(gaps(25, 40, &have, 1), vec![(30, 40)], "拉长了：只算多出来的");
        assert_eq!(gaps(0, 30, &[part(0, 10), part(11, 30)], 2), vec![], "不到一帧的缝不算");
        assert_eq!(cover(5, 25, &[part(0, 10), part(10, 20), part(5, 30)]), vec![part(5, 30)], "挑最少的几段");
        assert_eq!(cover(0, 30, &have), vec![part(0, 10), part(20, 30)]);
    }

    #[test]
    fn files_named_by_range() {
        let d = std::env::temp_dir().join(format!("yunxin-matte-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["0-500.mp4", "500-900.mp4", "900-1200.part.mp4", "x.mp4"] {
            std::fs::write(d.join(n), b"").unwrap();
        }
        let v = parts_in(&d, "m");
        assert_eq!(v.iter().map(|p| (p.from, p.to)).collect::<Vec<_>>(), vec![(0, 500), (500, 900)]);
        assert_eq!(v[0].file, "m/0-500.mp4");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn customer_edition_refuses_optional_models() {
        let d = std::env::temp_dir().join(format!("yunxin-cutout-customer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut s = crate::Session::create(&d, "抠像模式限制", crate::Config { customer: true, ..crate::Config::from_env() }).unwrap();
        for mode in [2, 4] {
            let e = cutout_action(&mut s, &json!({ "mode": mode }), &Reporter::silent()).unwrap_err();
            assert!(e.message.contains("当前版本不支持该抠像模式"), "{mode}: {}", e.message);
        }
        let e = cutout_action(&mut s, &json!({ "mode": 1 }), &Reporter::silent()).unwrap_err();
        assert!(!e.message.contains("当前版本不支持该抠像模式"), "{}", e.message);
        let _ = std::fs::remove_dir_all(&d);
    }
}
