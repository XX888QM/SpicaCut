
use crate::beat::{clip_of, meta, picked, prop_key, set_meta, src_key, text};
use crate::session::{media_err, oops, Reply, Session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use yunxin_core::query::display_name;
use yunxin_core::speed::timeline_len;
use yunxin_core::{to_secs, Clip, Crop, Id, Keyframe, Op, Project, Prop, Reporter, Result, Source, Speed, TrackKind, Us, SECOND};

const COLOR: &str = "auto_color";
const FIELDS: [&str; 7] = ["exposure", "contrast", "highlights", "shadows", "temperature", "tint", "saturation"];
const CAP: f64 = 0.3;
const WB_CAP: f64 = 0.1;
const MIN_SHOT: Us = SECOND / 2;

fn s1(t: Us) -> String {
    format!("{:.1}", to_secs(t))
}

fn pictures(p: &Project, ids: &[Id], keep: fn(&Source) -> bool, what: &str) -> Result<Vec<(usize, Clip)>> {
    if ids.is_empty() {
        return Ok(p
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == TrackKind::Video && !t.locked)
            .flat_map(|(i, t)| t.clips.iter().filter(|c| keep(&c.source)).map(move |c| (i, c.clone())))
            .collect());
    }
    ids.iter()
        .map(|id| {
            let (ti, c) = clip_of(p, id)?;
            if p.tracks[ti].kind != TrackKind::Video || !keep(&c.source) {
                return Err(oops(format!("「{}」是{}，{what}", display_name(c), c.source.label())));
            }
            if p.tracks[ti].locked {
                return Err(oops(format!("「{}」所在的轨道锁着，先解锁", display_name(c))));
            }
            Ok((ti, c.clone()))
        })
        .collect()
}

fn has_picture(s: &Source) -> bool {
    matches!(s, Source::Video { .. } | Source::Image { .. } | Source::Freeze { .. })
}

pub const SPLITS: [(&str, &str, usize); 5] = [("lr", "左右", 2), ("tb", "上下", 2), ("pip", "画中画", 2), ("three", "三分", 3), ("four", "四宫格", 4)];

const SPLIT_META: &str = "picture_split";
const LOOK_META: &str = "picture_motion";
const LAYOUT_PROPS: [Prop; 8] = [Prop::X, Prop::Y, Prop::ScaleX, Prop::ScaleY, Prop::CropLeft, Prop::CropTop, Prop::CropRight, Prop::CropBottom];
type Keys = BTreeMap<Prop, Vec<Keyframe>>;

#[derive(Serialize, Deserialize)]
struct BeforeSplit {
    track: Id,
    start: Us,
    rect: [f64; 4],
    crop: Crop,
    corner: f64,
    transition: Option<yunxin_core::Transition>,
    keys: Keys,
}

fn split_records(p: &Project) -> Result<BTreeMap<Id, BeforeSplit>> {
    let mut records: BTreeMap<Id, BeforeSplit> = serde_json::from_value(meta(p, SPLIT_META)).map_err(|_| oops("分屏位置记录损坏，无法还原"))?;
    let live: std::collections::HashSet<_> = p.all_clips().into_iter().map(|c| &c.id).collect();
    records.retain(|id, _| live.contains(id));
    Ok(records)
}

fn look_keys(c: &Clip, motion: &str) -> Keys {
    let points: &[(f64, f64)] = match motion {
        "push" => &[(0., 1.), (1., 1.07)],
        "pull" => &[(0., 1.07), (1., 1.)],
        "punch" => &[(0., 1.22), (0.012, 1.12887), (0.03, 1.06314), (0.06, 1.02951), (0.12, 1.02), (1., 1.1)],
        _ => return Keys::new(),
    };
    let t = &c.visual.transform;
    [(Prop::ScaleX, t.scale_x), (Prop::ScaleY, t.scale_y)].into_iter().map(|(prop, scale)| {
        let mut keys: Vec<_> = points.iter().map(|&(u, s)| Keyframe {
            at: c.moment_at(c.start + (u * c.len() as f64).round() as Us), value: scale * s, ..Default::default()
        }).collect();
        keys.sort_by_key(|k| k.at);
        keys.dedup_by_key(|k| k.at);
        (prop, keys)
    }).collect()
}

pub fn cells(kind: &str, w: f64, h: f64) -> Vec<[f64; 4]> {
    let short = w.min(h);
    let g = (short * 0.004).round().max(2.0) * 2.0;
    let row = |n: usize, size: f64| -> Vec<(f64, f64)> {
        if size < n as f64 + g * (n - 1) as f64 {
            let edge = |i: usize| size * i as f64 / n as f64;
            return (0..n).map(|i| (edge(i), edge(i + 1) - edge(i))).collect();
        }
        (0..n)
            .map(|i| {
                let each = (size - g * (n - 1) as f64) / n as f64;
                let a = (i as f64 * (each + g)).round();
                (a, (i as f64 * (each + g) + each).round() - a)
            })
            .collect()
    };
    let grid = |c: usize, r: usize| -> Vec<[f64; 4]> { row(r, h).into_iter().flat_map(|(y, ch)| row(c, w).into_iter().map(move |(x, cw)| [x, y, cw, ch])).collect() };
    match kind {
        "lr" => grid(2, 1),
        "tb" => grid(1, 2),
        "three" if w > h => grid(3, 1),
        "three" => grid(1, 3),
        "four" => grid(2, 2),
        _ => {
            let (m, pw) = ((short * 0.045).round(), (short * 0.36).round().max(1.0));
            let ph = if w > h { (pw * 0.5625).round() } else { (pw * 1.25).round() };
            vec![[0.0, 0.0, w, h], [w - pw - m, m, pw, ph]]
        }
    }
}

pub const TOP_THIRD: (f64, f64) = (0.5, 1.0 / 3.0);

pub fn cover(sw: f64, sh: f64, w: f64, h: f64, [cx, cy, cw, ch]: [f64; 4], (ax, ay): (f64, f64), (fh, fv): (bool, bool)) -> (f64, f64, f64, Crop) {
    let contain = (w / sw).min(h / sh);
    let s = (cw / sw).max(ch / sh);
    let (dw, dh) = (sw * s, sh * s);
    let wx = (ax * dw - cw / 2.0).clamp(0.0, (dw - cw).max(0.0));
    let wy = (ay * dh - ch / 2.0).clamp(0.0, (dh - ch).max(0.0));
    let crop = Crop { left: wx / dw, top: wy / dh, right: ((dw - cw - wx) / dw).max(0.0), bottom: ((dh - ch - wy) / dh).max(0.0) };
    let (sx, sy) = (if fh { dw - cw - wx } else { wx }, if fv { dh - ch - wy } else { wy });
    (cx - sx + dw / 2.0 - w / 2.0, cy - sy + dh / 2.0 - h / 2.0, s / contain, crop)
}

pub fn auto_color(rgba: &[u8]) -> [f64; 7] {
    let n = rgba.len() / 4;
    let lin = |v: f64| (v / 255.0).powf(2.2);
    let mut hist = [0u32; 256];
    let (mut logs, mut sat, mut sats) = (0.0, 0.0, 0usize);
    for px in rgba.chunks_exact(4) {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        hist[y.round().clamp(0.0, 255.0) as usize] += 1;
        logs += (lin(y) + 0.004).log2();
        let hi = r.max(g).max(b);
        let s = if hi > 0.0 { (hi - r.min(g).min(b)) / hi } else { 0.0 };
        if y > 25.0 && y < 235.0 {
            sat += s;
            sats += 1;
        }
    }
    if n == 0 {
        return [0.0; 7];
    }
    let nf = n as f64;
    let at = |part: f64| {
        let (mut k, mut sum) = (0usize, 0u64);
        loop {
            sum += hist[k] as u64;
            if k >= 255 || sum as f64 >= nf * part {
                break;
            }
            k += 1;
        }
        k as f64 / 255.0
    };
    let share = |from: f64, to: f64| ((from * 255.0).round() as usize..=(to * 255.0).round() as usize).map(|k| hist[k] as f64).sum::<f64>() / nf;
    let keep = |v: f64, lo: f64, hi: f64, least: f64| {
        let x = v.clamp(lo, hi);
        if x.abs() < least {
            0.0
        } else {
            x
        }
    };
    let mid = 2f64.powf(logs / nf) - 0.004;
    let top = lin(at(0.98) * 255.0);
    let mut stops = (0.16 / mid.max(0.004)).log2() * 0.55;
    if stops > 0.0 {
        stops = stops.min((1.0 / top.max(0.05)).log2().max(0.0) + 0.3);
    }
    let (rb, gc) = cast(rgba);
    let range = at(0.98) - at(0.02);
    let (hot, dark) = (share(0.97, 1.0), share(0.0, 0.06));
    let color = if sats > 0 { sat / sats as f64 } else { 0.3 };
    [
        keep(rb * 125.0, -10.0, 10.0, 2.0).round(),
        keep(gc * 100.0, -10.0, 10.0, 2.0).round(),
        (keep(stops, -0.6, 0.7, 0.08) * 20.0).round() / 20.0,
        keep((0.84 - range) * 110.0, 0.0, 30.0, 3.0).round(),
        -keep((hot - 0.01) * 500.0, 0.0, 35.0, 3.0).round(),
        keep((dark - 0.04) * 150.0, 0.0, 30.0, 3.0).round(),
        keep((0.34 - color) * 120.0, 0.0, 30.0, 3.0).round(),
    ]
}

pub fn cast(rgba: &[u8]) -> (f64, f64) {
    let lin = |v: u8| (v as f64 / 255.0).powf(2.2);
    let n = rgba.len() / 4;
    let mut bright: Vec<(f64, &[u8])> = rgba.chunks_exact(4).map(|p| (0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64, p)).filter(|(y, _)| *y < 250.0).collect();
    bright.sort_by(|a, b| b.0.total_cmp(&a.0));
    let band = |a: f64, b: f64| -> Option<(f64, f64)> {
        let (from, to) = (((a * n as f64) as usize).min(bright.len()), ((b * n as f64) as usize).min(bright.len()));
        let calm: Vec<&[u8]> = bright[from..to].iter().map(|x| x.1).filter(|p| { let hi = p[0].max(p[1]).max(p[2]) as f64; hi > 0.0 && (hi - p[0].min(p[1]).min(p[2]) as f64) / hi < 0.3 }).collect();
        if (calm.len() as f64) < n as f64 * 0.005 {
            return None;
        }
        let sum = |c: usize| calm.iter().map(|p| lin(p[c])).sum::<f64>().max(1e-9);
        let (r, g, b) = (sum(0), sum(1), sum(2));
        Some(((b / r).log2() / 2.0, (g / (r * b).sqrt()).log2()))
    };
    let agree = |x: Option<f64>, y: Option<f64>, least: f64| match (x, y) {
        (Some(a), Some(b)) if a * b > 0.0 && a.abs() >= least && b.abs() >= least => a.signum() * a.abs().min(b.abs()),
        _ => 0.0,
    };
    let (top, next) = (band(0.0, 0.02), band(0.02, 0.06));
    (agree(top.map(|x| x.0), next.map(|x| x.0), 0.04), agree(top.map(|x| x.1), next.map(|x| x.1), 0.03))
}

pub fn to_adjust(v: [f64; 7]) -> Vec<(&'static str, f64)> {
    let [temperature, tint, exposure, contrast, highlights, shadows, vibrance] = v;
    let k = |x: f64| ((x.clamp(-CAP, CAP)) * 100.0).round() / 100.0;
    let wb = |x: f64| ((x.clamp(-WB_CAP, WB_CAP)) * 100.0).round() / 100.0;
    vec![
        ("exposure", k(exposure / 2.0)),
        ("contrast", k(contrast / 100.0)),
        ("highlights", k(highlights / 100.0)),
        ("shadows", k(shadows / 100.0)),
        ("temperature", wb(temperature / 100.0)),
        ("tint", wb(tint / 100.0)),
        ("saturation", k(vibrance / 100.0)),
    ]
}

fn adjust_of(c: &Clip, f: &str) -> f64 {
    serde_json::to_value(&c.visual.adjust).ok().and_then(|v| v[f].as_f64()).unwrap_or(0.0)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Graded {
    src: String,
    values: std::collections::BTreeMap<String, f64>,
}

fn graded(p: &Project) -> Vec<Graded> {
    serde_json::from_value(meta(p, COLOR)["recs"].clone()).unwrap_or_default()
}

fn graded_by(c: &Clip, g: &Graded) -> bool {
    g.src == src_key(c) && FIELDS.iter().all(|f| (adjust_of(c, f) - g.values.get(*f).copied().unwrap_or(0.0)).abs() < 1e-9)
}

impl Session {
    fn picture_size(&self, c: &Clip) -> Result<(f64, f64)> {
        let p = self.project();
        match c.source.path() {
            Some(rel) => {
                let v = self.probe(rel)?.video.ok_or_else(|| oops(format!("「{}」没有画面", display_name(c))))?;
                let (w, h) = v.display_size();
                Ok((w as f64, h as f64))
            }
            None => Ok((p.stage.width as f64, p.stage.height as f64)),
        }
    }

    fn face_anchor(&self, c: &Clip, det: &mut Option<Option<yunxin_vision::face::yunet::YuNet>>) -> Option<(f64, f64)> {
        use yunxin_vision::face::FaceDetector;
        let mid = c.moment_at(c.start + c.len() / 2);
        if let Some(m) = c.face_mask.as_ref().filter(|m| m.faces) {
            if let Some(g) = m.at(mid).iter().max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))) {
                return Some((g.x + g.w / 2.0, g.y + g.h / 2.0));
            }
        }
        let path = c.source.path()?;
        let yn = det.get_or_insert_with(|| self.yunet().ok()).as_mut()?;
        let src = yunxin_media::Source::open(&self.tools().ok()?, &self.abs(path)).ok()?;
        let (w, h) = src.info().video.as_ref()?.fit_within(480, 480);
        let t = match &c.source {
            Source::Freeze { at, .. } => *at,
            Source::Image { .. } => 0,
            _ => mid,
        };
        let f = src.frame_at(to_secs(t), &yunxin_media::FrameOpts::rgba(w, h)).ok()?;
        let bgr: Vec<u8> = f.data.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        let sure = yn.sure();
        let found = yn.detect(&bgr, w as usize, h as usize, false).ok()?;
        let b = found.iter().filter(|b| b.conf >= sure).max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))?;
        Some((b.x + b.w / 2.0, b.y + b.h / 2.0))
    }

    pub fn pic_split(&mut self, input: &Value) -> Result<Reply> {
        let kind = text(input, "kind").or_else(|| text(input, "layout")).ok_or_else(|| oops("kind 要填：lr 左右 / tb 上下 / pip 画中画 / three 三分 / four 四宫格 / off 去掉"))?;
        let ids = picked(input);
        if ids.is_empty() {
            return Err(oops("先在时间线上选中要分屏的片段（按住 ⌘ 多选）"));
        }
        if ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
            return Err(oops("分屏不能重复选择同一段画面"));
        }
        let p = self.project();
        let mut list = pictures(p, &ids, |s| !matches!(s, Source::Audio { .. }), "分屏只能用画面（视频、图片）")?;
        let mut saved = split_records(p)?;
        if kind == "off" {
            let mut ops = Vec::new();
            let mut restored = Vec::new();
            list.sort_by_key(|(_, c)| saved.get(&c.id).map(|old| old.start));
            for (ti, c) in list {
                let Some(old) = saved.remove(&c.id) else { continue };
                if old.start < 0 || old.start.checked_add(c.len()).is_none_or(|end| end > i64::MAX / 2) {
                    return Err(oops("分屏原位置超出了时间线范围"));
                }
                let mut t = c.visual.transform;
                [t.x, t.y, t.scale_x, t.scale_y] = old.rect;
                for (path, value) in [("/visual/transform", json!(t)), ("/visual/crop", json!(old.crop)), ("/visual/corner_radius", json!(old.corner))] {
                    ops.push(Op::Set { clip: c.id.clone(), path: path.into(), value });
                }
                for (prop, keys) in old.keys {
                    if LAYOUT_PROPS.contains(&prop) && !c.keyframes.contains_key(&prop) {
                        ops.push(Op::Set { clip: c.id.clone(), path: format!("/keyframes/{}", prop_key(prop)), value: json!(keys) });
                    }
                }
                if p.tracks[ti].id != old.track || c.start != old.start {
                    ops.push(Op::Move { clip: c.id.clone(), start: old.start, track: Some(old.track) });
                }
                if c.transition.is_none() && old.transition.is_some() {
                    ops.push(Op::Set { clip: c.id.clone(), path: "/transition".into(), value: json!(old.transition) });
                }
                restored.push(c.id);
            }
            if restored.is_empty() {
                return Err(oops("选中的片段没有分屏"));
            }
            ops.push(set_meta(SPLIT_META, &json!(saved)));
            self.apply(&ops, "去掉分屏")?;
            return Ok(Reply::new(vec![format!("分屏去掉了（{} 段）", restored.len())], json!({"kind":"off", "clips":restored})));
        }
        let (_, title, need) = *SPLITS.iter().find(|x| x.0 == kind).ok_or_else(|| oops(format!("没有这种分屏：{kind}")))?;
        if list.len() != need {
            return Err(oops(format!("{title}分屏要正好选中 {need} 段画面，现在选了 {} 段", list.len())));
        }
        list.sort_by_key(|(t, c)| (c.start, if saved.contains_key(&c.id) { *t } else { usize::MAX - *t }));
        let (w, h) = (p.stage.width as f64, p.stage.height as f64);
        let places = cells(kind, w, h);
        let at = list[0].1.start;
        let (mut sizes, mut anchors, mut det, mut faces) = (Vec::new(), Vec::new(), None, 0);
        for (_, c) in &list {
            sizes.push(self.picture_size(c)?);
            let a = self.face_anchor(c, &mut det);
            faces += usize::from(a.is_some());
            anchors.push(a.unwrap_or(TOP_THIRD));
        }
        let p = self.project();
        let mut order: Vec<Id> = p.tracks.iter().map(|t| t.id.clone()).collect();
        let mut placed: Vec<(Id, Us, Us)> = Vec::new();
        let mut used = list[0].0;
        let (mut ops, mut out, mut dropped) = (Vec::new(), Vec::new(), false);
        let mut next = p.next_id + 1;
        for (i, ((ti, c), cell)) in list.iter().zip(&places).enumerate() {
            let (sw, sh) = sizes[i];
            let (x, y, mut scale, crop) = cover(sw, sh, w, h, *cell, anchors[i], (c.visual.transform.flip_h, c.visual.transform.flip_v));
            if c.visual.fill == Some(yunxin_core::ClipFill::Cover) {
                scale *= (w / sw).min(h / sh) / (w / sw).max(h / sh);
            }
            let mut tf = c.visual.transform.clone();
            let old = saved.entry(c.id.clone()).or_insert_with(|| BeforeSplit {
                track: p.tracks[*ti].id.clone(), start: c.start, rect: [tf.x, tf.y, tf.scale_x, tf.scale_y], crop: c.visual.crop.clone(),
                corner: c.visual.corner_radius, transition: c.transition.clone(), keys: Keys::new(),
            });
            (tf.x, tf.y, tf.scale_x, tf.scale_y) = (x.round(), y.round(), scale, scale);
            ops.push(Op::Set { clip: c.id.clone(), path: "/visual/transform".into(), value: serde_json::to_value(&tf).unwrap_or_default() });
            ops.push(Op::Set { clip: c.id.clone(), path: "/visual/crop".into(), value: serde_json::to_value(&crop).unwrap_or_default() });
            if kind == "pip" && i == 1 {
                ops.push(Op::Set { clip: c.id.clone(), path: "/visual/corner_radius".into(), value: json!(((w.min(h) * 0.022) / cell[2].min(cell[3])).min(0.5)) });
            } else if old.corner != c.visual.corner_radius {
                ops.push(Op::Set { clip: c.id.clone(), path: "/visual/corner_radius".into(), value: json!(old.corner) });
            }
            for pr in LAYOUT_PROPS {
                if let Some(keys) = c.keyframes.get(&pr) {
                    old.keys.insert(pr, keys.clone());
                    ops.push(Op::Set { clip: c.id.clone(), path: format!("/keyframes/{}", prop_key(pr)), value: json!([]) });
                    dropped = true;
                }
            }
            let len = c.len();
            let track = if i == 0 {
                if c.start != at {
                    ops.push(Op::Move { clip: c.id.clone(), start: at, track: None });
                }
                p.tracks[*ti].id.clone()
            } else {
                let free = |tid: &Id| {
                    let t = p.tracks.iter().find(|t| &t.id == tid);
                    let busy = t.is_some_and(|t| t.locked || t.kind != TrackKind::Video || t.clips.iter().any(|o| o.id != c.id && o.start < at + len && o.end() > at));
                    !busy && !placed.iter().any(|(pt, a, b)| pt == tid && *a < at + len && *b > at)
                };
                let tid = match order.iter().skip(used + 1).find(|tid| free(tid)) {
                    Some(t) => t.clone(),
                    None => {
                        while p.id_taken(&format!("split{next}")) {
                            next += 1;
                        }
                        let id = Id(format!("split{next}"));
                        next += 1;
                        ops.push(Op::AddTrack { kind: TrackKind::Video, at: Some(used + 1), name: String::new(), id: Some(id.clone()) });
                        order.insert(used + 1, id.clone());
                        id
                    }
                };
                ops.push(Op::Move { clip: c.id.clone(), start: at, track: Some(tid.clone()) });
                tid
            };
            used = order.iter().position(|t| *t == track).unwrap_or(used);
            placed.push((track.clone(), at, at + len));
            out.push(json!({ "id": c.id, "track": track, "x": cell[0], "y": cell[1], "w": cell[2], "h": cell[3] }));
        }
        let lens: Vec<Us> = list.iter().map(|(_, c)| c.len()).collect();
        ops.push(set_meta(SPLIT_META, &json!(saved)));
        self.apply(&ops, "分屏")?;
        let mut lines = vec![format!("{title}分屏做好了（{} 段，从 {} 秒起）", list.len(), s1(at))];
        if lens.iter().max().unwrap_or(&0) - lens.iter().min().unwrap_or(&0) > SECOND / 10 {
            lines.push(format!("几段长短不一样（{} 秒），短的先没，那一格会变黑", lens.iter().map(|&l| s1(l)).collect::<Vec<_>>().join("、")));
        }
        if dropped {
            lines.push("原来的位置、缩放、裁剪关键帧已暂存，去掉分屏时恢复".into());
        }
        lines.push(if faces == list.len() {
            "每一格都按脸取景".to_string()
        } else {
            format!("{faces} 段按脸取景，{} 段没找到脸（没装人脸模型或画面里没人），按上三分之一取景", list.len() - faces)
        });
        lines.push("几段的声音都留着，不要的自己关掉".into());
        Ok(Reply::new(lines, json!({ "kind": kind, "cells": out })))
    }

    pub fn pic_shots(&mut self, input: &Value, r: &Reporter) -> Result<Reply> {
        let p = self.project();
        let list = pictures(p, &picked(input), |s| matches!(s, Source::Video { .. }), "按镜头切开只能切视频")?;
        if list.is_empty() {
            return Err(oops("片子里没有视频"));
        }
        let (mut ops, mut found, mut count) = (Vec::new(), serde_json::Map::new(), 0);
        for (i, (_, c)) in list.iter().enumerate() {
            r.report("按镜头切开", i as u64, list.len() as u64, &format!("看「{}」", display_name(c)));
            r.check()?;
            let file = self.abs(c.source.path().unwrap_or_default());
            let f = yunxin_vision::ffmpeg::facts(&file)?;
            let (_, ks) = yunxin_vision::ffmpeg::hard_cuts(&file, c.src_in, Some(c.src_len()), &f, r)?;
            let mut keep = Vec::new();
            let mut last = c.src_in;
            for k in ks {
                let m = c.src_in + (k as f64 * 1e6 / f.fps).ceil() as Us;
                if m - last >= MIN_SHOT && c.src_out - m >= MIN_SHOT {
                    keep.push(m);
                    last = m;
                }
            }
            if keep.is_empty() {
                continue;
            }
            let mut at: Vec<Us> = keep.iter().filter_map(|&m| c.time_of_moment(m)).collect();
            at.sort_unstable_by(|a, b| b.cmp(a));
            at.dedup();
            count += at.len();
            ops.extend(at.into_iter().map(|t| Op::Split { clip: c.id.clone(), at: t }));
            found.insert(c.id.to_string(), json!(keep.iter().map(|&m| to_secs(m)).collect::<Vec<_>>()));
        }
        r.report("按镜头切开", list.len() as u64, list.len() as u64, "");
        if ops.is_empty() {
            return Ok(Reply::new(vec!["没找到镜头切换的地方，这段画面是一个镜头拍的".into()], json!({ "cuts": {}, "count": 0 })));
        }
        let n = found.len();
        self.apply(&ops, "按镜头切开")?;
        Ok(Reply::new(vec![format!("找到 {count} 处镜头切换，切成了 {} 段", count + n)], json!({ "cuts": found, "count": count })))
    }

    pub fn color_auto(&mut self, input: &Value, r: &Reporter) -> Result<Reply> {
        let p = self.project();
        let recs = graded(p);
        let list = pictures(p, &picked(input), has_picture, "智能调色只能调视频、图片")?;
        let mut ops = Vec::new();
        if input.get("off") == Some(&Value::Bool(true)) {
            let mut n = 0;
            for (_, c) in &list {
                let fields: Vec<&String> = recs.iter().filter(|g| g.src == src_key(c)).flat_map(|g| g.values.iter().filter(|(f, v)| **v != 0.0 && (adjust_of(c, f) - **v).abs() < 1e-9).map(|(f, _)| f)).collect();
                n += usize::from(!fields.is_empty());
                ops.extend(fields.into_iter().map(|f| Op::Set { clip: c.id.clone(), path: format!("/visual/adjust/{f}"), value: json!(0.0) }));
            }
            if n == 0 {
                return Err(oops("还没有做过智能调色"));
            }
            let live = self.graded_live(&ops, recs)?;
            ops.push(live);
            self.apply(&ops, "去掉智能调色")?;
            return Ok(Reply::new(vec![format!("智能调色去掉了（{n} 段）")], json!({ "clips": n })));
        }
        let force = input.get("force") == Some(&Value::Bool(true));
        let tools = self.tools()?;
        let (mut done, mut skipped, mut even, mut added) = (serde_json::Map::new(), Vec::new(), 0, Vec::new());
        for (i, (_, c)) in list.iter().enumerate() {
            r.report("智能调色", i as u64, list.len() as u64, &format!("看「{}」", display_name(c)));
            r.check()?;
            let touched = FIELDS.iter().any(|f| adjust_of(c, f) != 0.0) || c.keyframes.keys().any(|k| FIELDS.contains(&prop_key(*k).as_str()));
            if touched && !force && !recs.iter().any(|g| graded_by(c, g)) {
                skipped.push(display_name(c));
                continue;
            }
            let src = yunxin_media::Source::open(&tools, &self.abs(c.source.path().unwrap_or_default())).map_err(media_err)?;
            let opts = yunxin_media::FrameOpts::rgba(96, 96);
            let moments: Vec<f64> = match &c.source {
                Source::Video { .. } => [0.06, 0.18, 0.31, 0.43, 0.56, 0.68, 0.81, 0.93].iter().map(|u| to_secs(c.src_in) + to_secs(c.src_len()) * u).collect(),
                Source::Freeze { at, .. } => vec![to_secs(*at)],
                _ => vec![0.0],
            };
            let mut px = Vec::new();
            for t in moments {
                r.check()?;
                px.extend(src.frame_at(t, &opts).map_err(media_err)?.data);
            }
            let vals = to_adjust(auto_color(&px));
            for (f, v) in &vals {
                ops.push(Op::Set { clip: c.id.clone(), path: format!("/visual/adjust/{f}"), value: json!(v) });
            }
            if vals.iter().all(|(_, v)| *v == 0.0) {
                even += 1;
            }
            let values: std::collections::BTreeMap<String, f64> = vals.iter().map(|(f, v)| (f.to_string(), *v)).collect();
            done.insert(c.id.to_string(), json!(values));
            added.push(Graded { src: src_key(c), values });
        }
        r.report("智能调色", list.len() as u64, list.len() as u64, "");
        if done.is_empty() {
            return Err(oops(if skipped.is_empty() { "没有能调的画面".to_string() } else { format!("这些自己调过，没动（要重调加 force）：{}", skipped.join("、")) }));
        }
        let live = self.graded_live(&ops, recs.into_iter().chain(added).collect())?;
        ops.push(live);
        self.apply(&ops, "智能调色")?;
        let mut lines = vec![format!("调好了 {} 段（明暗、反差、偏色、浓淡，每项最多拉 30%）", done.len())];
        if even > 0 {
            lines.push(format!("其中 {even} 段本来就挺正，没拉"));
        }
        if !skipped.is_empty() {
            lines.push(format!("这些自己调过，没动（要重调加 force）：{}", skipped.join("、")));
        }
        Ok(Reply::new(lines, json!({ "clips": done, "skipped": skipped })))
    }

    fn graded_live(&self, ops: &[Op], mut all: Vec<Graded>) -> Result<Op> {
        let after = yunxin_core::apply(self.project(), ops)?.project;
        let clips = after.all_clips();
        all.retain(|g| clips.iter().any(|c| graded_by(c, g)));
        all.dedup();
        Ok(set_meta(COLOR, &json!({ "recs": all })))
    }

    pub fn pic_look(&mut self, input: &Value) -> Result<Reply> {
        let name = text(input, "name").or_else(|| text(input, "look")).ok_or_else(|| oops("name 要填风格：cinema 电影感 / warm 温暖日常 / dynamic 动感 / fresh 日系清新 / retro 复古胶片 / mono 黑白纪实 / cyber 赛博 / off 去掉"))?;
        let look = match name {
            "off" => None,
            n => Some(yunxin_render_fx::filters::find_look(n).ok_or_else(|| oops(format!("没有这个风格：{n}（cinema / warm / dynamic / fresh / retro / mono / cyber / off）")))?),
        };
        let p = self.project();
        let mut list = pictures(p, &picked(input), has_picture, "风格只能加在视频、图片上")?;
        list.sort_by_key(|(t, c)| (*t, c.start));
        let mut splits = split_records(p)?;
        let mut motions: BTreeMap<Id, Keys> = serde_json::from_value(meta(p, LOOK_META)).map_err(|_| oops("风格推拉记录损坏，无法还原"))?;
        let is_look = |c: &Clip| c.visual.filter.as_ref().is_some_and(|f| yunxin_render_fx::filters::find_look(&f.name).is_some());
        let (mut ops, mut replaced) = (Vec::new(), Vec::new());
        let (mut n, mut moved, mut split_changed) = (0, 0, false);
        for (_, c) in &mut list {
            match look {
                None if is_look(c) => ops.push(Op::Set { clip: c.id.clone(), path: "/visual/filter".into(), value: Value::Null }),
                None if !motions.contains_key(&c.id) => continue,
                None => {}
                Some(l) => {
                    if let Some(f) = c.visual.filter.as_ref().filter(|_| !is_look(c)) {
                        replaced.push(format!("「{}」的滤镜 {}", display_name(c), f.name));
                    }
                    ops.push(Op::Set { clip: c.id.clone(), path: "/visual/filter".into(), value: json!({ "name": l.id, "intensity": 1.0 }) });
                }
            }
            n += 1;
            if let Some(keys) = motions.remove(&c.id) {
                for (prop, generated) in keys {
                    if !matches!(prop, Prop::ScaleX | Prop::ScaleY) {
                        continue;
                    }
                    if let Some(old) = splits.get_mut(&c.id) {
                        if old.keys.get(&prop) == Some(&generated) {
                            old.keys.remove(&prop);
                            split_changed = true;
                        }
                    } else if c.keyframes.get(&prop) == Some(&generated) {
                        c.keyframes.remove(&prop);
                        ops.push(Op::Set { clip: c.id.clone(), path: format!("/keyframes/{}", prop_key(prop)), value: json!([]) });
                    }
                }
            }
            let Some(l) = look.filter(|l| !l.motions.is_empty()) else { continue };
            let t = &c.visual.transform;
            if splits.contains_key(&c.id) || !c.speed.is_normal() || c.visual.anim != Default::default()
                || c.keyframes.keys().any(|k| *k != Prop::Volume) || c.visual.crop != Crop::default()
                || t.scale_x - 2. * t.x.abs() / (p.stage.width as f64) < 0.98 || t.scale_y - 2. * t.y.abs() / (p.stage.height as f64) < 0.98 {
                continue;
            }
            let keys = look_keys(c, l.motions[moved % l.motions.len()]);
            for (prop, frames) in &keys {
                ops.push(Op::Set { clip: c.id.clone(), path: format!("/keyframes/{}", prop_key(*prop)), value: json!(frames) });
            }
            motions.insert(c.id.clone(), keys);
            moved += 1;
        }
        if ops.is_empty() {
            return Err(oops(if look.is_none() { "还没有加过风格" } else { "没有能加风格的画面" }));
        }
        if split_changed {
            ops.push(set_meta(SPLIT_META, &json!(splits)));
        }
        if moved > 0 || p.meta.contains_key(LOOK_META) {
            let live: std::collections::HashSet<_> = p.all_clips().into_iter().map(|c| &c.id).collect();
            motions.retain(|id, _| live.contains(id));
            ops.push(set_meta(LOOK_META, &json!(motions)));
        }
        self.apply(&ops, if look.is_some() { "一键风格" } else { "去掉风格" })?;
        let mut lines = vec![match look {
            Some(l) => format!("换成「{}」了（{n} 段）", l.name),
            None => format!("风格去掉了（{n} 段）"),
        }];
        if moved > 0 {
            lines.push(format!("给 {moved} 段加了推拉"));
        }
        if !replaced.is_empty() {
            lines.push(format!("原来的滤镜换成了风格：{}", replaced.join("、")));
        }
        Ok(Reply::new(lines, json!({ "look": look.map(|l| l.id), "clips": n })))
    }

    pub fn speed_all(&mut self, input: &Value) -> Result<Reply> {
        let rate = input.get("rate").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0).ok_or_else(|| oops("rate 要填倍数：2 = 快一倍，0.5 = 慢一倍"))?;
        if (rate - 1.0).abs() < 1e-9 {
            return Err(oops("rate 是 1，片子不用变"));
        }
        let p = self.project();
        if let Some(t) = p.tracks.iter().find(|t| t.locked && !t.clips.is_empty()) {
            return Err(oops(format!("轨道「{}」锁着，整片变速要所有轨道一起变，先解锁", t.display_name(p.tracks.iter().position(|x| x.id == t.id).unwrap_or(0)))));
        }
        let before = yunxin_core::duration(p);
        if before <= 0 {
            return Err(oops("片子是空的"));
        }
        let sc = |t: Us| (t as f64 / rate).round() as Us;
        let (mut adds, mut bad, mut all) = (Vec::new(), Vec::new(), Vec::new());
        for t in &p.tracks {
            let mut clips: Vec<&Clip> = t.clips.iter().collect();
            clips.sort_by_key(|c| c.start);
            let (mut old_end, mut new_end) = (Us::MIN, 0);
            for c in clips {
                all.push(c.id.clone());
                let mut n = c.clone();
                n.start = if c.start == old_end { new_end } else { sc(c.start).max(new_end) };
                if c.takes_speed() {
                    n.speed = match &c.speed {
                        Speed::Constant(s) => Speed::Constant(s * rate),
                        Speed::Curve(pts) => Speed::Curve(pts.iter().map(|[u, v]| [*u, v * rate]).collect()),
                    };
                    let ok = match &n.speed {
                        Speed::Constant(s) => (0.1..=100.0).contains(s),
                        Speed::Curve(pts) => pts.iter().all(|[_, v]| (0.1..=10.0).contains(v)),
                    };
                    if !ok {
                        bad.push(display_name(c));
                    }
                } else {
                    let len = sc(c.len()).max(1);
                    let (a, a2) = (c.src_in, sc(c.src_in));
                    let m = |x: Us| a2 + sc(x - a);
                    (n.src_in, n.src_out) = (a2, a2 + len);
                    for k in n.keyframes.values_mut().flatten() {
                        k.at = m(k.at);
                    }
                    if let Source::Cue(q) = &mut n.source {
                        for w in &mut q.words {
                            (w.start, w.end) = (m(w.start), m(w.end));
                        }
                    }
                }
                if let Some(tr) = &mut n.transition {
                    tr.duration = sc(tr.duration).max(1);
                }
                (n.audio.fade_in, n.audio.fade_out) = (sc(c.audio.fade_in), sc(c.audio.fade_out));
                for a in [&mut n.visual.anim.enter, &mut n.visual.anim.exit, &mut n.visual.anim.looped].into_iter().flatten() {
                    a.duration = sc(a.duration).max(1);
                }
                old_end = c.end();
                new_end = n.start + if n.takes_speed() { timeline_len(&n.speed, n.src_len()) } else { n.len() };
                adds.push(Op::AddClip { track: t.id.clone(), clip: n });
            }
        }
        if !bad.is_empty() {
            return Err(oops(format!("整批没有改：这些片段变完超出能变的范围（常速 0.1–100 倍，曲线 0.1–10 倍）：{}", bad.join("、"))));
        }
        let markers: Vec<Value> = p.markers.iter().map(|m| { let mut v = serde_json::to_value(m).unwrap_or_default(); v["at"] = json!(sc(m.at)); v }).collect();
        let (magnet, linkage) = (p.settings.magnet, p.settings.linkage);
        let mut ops = vec![
            Op::SetProject { path: "/settings/linkage".into(), value: json!(false) },
            Op::SetProject { path: "/settings/magnet".into(), value: json!(false) },
            Op::Delete { clips: all, ripple: false },
        ];
        ops.extend(adds);
        ops.push(Op::SetProject { path: "/markers".into(), value: json!(markers) });
        ops.push(Op::SetProject { path: "/settings/magnet".into(), value: json!(magnet) });
        ops.push(Op::SetProject { path: "/settings/linkage".into(), value: json!(linkage) });
        self.apply(&ops, "整片变速")?;
        let after = yunxin_core::duration(self.project());
        Ok(Reply::new(
            vec![format!("整片变成 {rate} 倍速了：{} 秒 → {} 秒（字幕、标记、关键帧都跟着，声音不变调）", s1(before), s1(after))],
            json!({ "rate": rate, "before": before, "after": after }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 分屏格子_横竖屏都铺满() {
        for (w, h) in [(1080.0, 1920.0), (1920.0, 1080.0)] {
            for kind in ["lr", "tb", "three", "four"] {
                let c = cells(kind, w, h);
                let area: f64 = c.iter().map(|x| x[2] * x[3]).sum();
                assert!(area > w * h * 0.97 && area <= w * h, "{kind} {w}x{h}：格子要差不多铺满（只差缝）");
                assert!(c.iter().all(|x| x[0] >= 0.0 && x[1] >= 0.0 && x[0] + x[2] <= w && x[1] + x[3] <= h));
            }
            assert_eq!(cells("three", w, h).iter().filter(|x| x[0] == 0.0).count(), if w > h { 1 } else { 3 }, "三分：横屏三列、竖屏三行");
        }
        let cell = cells("tb", 1080.0, 1920.0)[0];
        let (x, y, s, crop) = cover(1920.0, 1080.0, 1080.0, 1920.0, cell, (0.5, 0.5), (false, false));
        assert!(x.abs() < 1.0 && y < -400.0, "上半格中心在上面：{x} {y}");
        let shown_h = 1080.0 * (1080.0 / 1920.0) * s * (1.0 - crop.top - crop.bottom);
        assert!((shown_h - cell[3]).abs() < 1.0 && crop.top < 1e-9 && crop.left > 0.1, "高正好一格、左右裁：{s} {crop:?}");
        let (_, y, s, crop) = cover(1080.0, 1920.0, 1080.0, 1920.0, cell, TOP_THIRD, (false, false));
        let (dh, top_px) = (1920.0 * s, crop.top * 1920.0 * s);
        assert!(crop.top < crop.bottom && (dh * (1.0 - crop.top - crop.bottom) - cell[3]).abs() < 1.0, "{crop:?}");
        assert!((y + 960.0 - dh / 2.0 + top_px - cell[1]).abs() < 1.0, "留下那块的上沿对着格子上沿：{y}");
        let (_, _, _, c) = cover(1080.0, 1920.0, 1080.0, 1920.0, cell, (0.5, 0.0), (false, false));
        assert_eq!(c.top, 0.0);
    }

    #[test]
    fn 智能调色_暖色背景不当偏色_白衣服偏蓝才拉() {
        let px = |r: u8, g: u8, b: u8, k: usize| std::iter::repeat_n([r, g, b, 255], k).flatten();
        let warm: Vec<u8> = px(200, 180, 160, 7000).chain(px(240, 240, 238, 1000)).chain(px(40, 35, 30, 2000)).collect();
        assert_eq!(cast(&warm), (0.0, 0.0), "米色背景不是偏色");
        let blue: Vec<u8> = px(160, 170, 190, 7000).chain(px(200, 220, 245, 1000)).chain(px(30, 35, 45, 2000)).collect();
        assert!(cast(&blue).0 > 0.04, "{:?}", cast(&blue));
        let loud: Vec<u8> = px(250, 60, 40, 3000).chain(px(30, 30, 30, 7000)).collect();
        assert_eq!(cast(&loud), (0.0, 0.0));
    }

    #[test]
    fn 智能调色_偏蓝的灰画面往暖拉_最多三成() {
        let px: Vec<u8> = (0..96 * 96).flat_map(|i| { let v = 60 + (i % 40) as u8; [v, v, v + 30, 255] }).collect();
        let a = to_adjust(auto_color(&px));
        let get = |k: &str| a.iter().find(|x| x.0 == k).unwrap().1;
        assert!(get("temperature") > 0.0 && get("temperature") <= WB_CAP, "偏蓝要往暖拉，最多 0.1：{a:?}");
        assert!(get("exposure") > 0.0 && get("contrast") > 0.0, "暗、灰：提亮、加反差：{a:?}");
        assert!(a.iter().all(|(_, v)| v.abs() <= CAP + 1e-9));
        let ok = to_adjust(auto_color(&(0..96 * 96).flat_map(|i| { let v = (i * 255 / (96 * 96)) as u8; [v, v, v, 255] }).collect::<Vec<u8>>()));
        let get = |k: &str| ok.iter().find(|x| x.0 == k).unwrap().1;
        assert!(get("temperature") == 0.0 && get("tint") == 0.0 && get("exposure").abs() <= 0.1 && get("contrast") == 0.0, "{ok:?}");
    }
}
