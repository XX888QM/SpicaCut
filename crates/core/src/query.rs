
use crate::keyframe::{sample, Prop};
use crate::model::*;
use crate::time::{fmt_time, Us};
use serde::{Deserialize, Serialize};


pub fn tracks_end(tracks: &[Track]) -> Us {
    tracks.iter().filter(|t| t.kind != TrackKind::Caption).flat_map(|t| t.clips.iter().map(|c| c.end())).max().unwrap_or(0)
}

pub fn duration(p: &Project) -> Us {
    tracks_end(&p.tracks)
}

pub fn find_clip<'a>(p: &'a Project, id: &Id) -> Option<(&'a Track, &'a Clip)> {
    p.tracks.iter().find_map(|t| t.clips.iter().find(|c| &c.id == id).map(|c| (t, c)))
}

pub fn display_name(c: &Clip) -> String {
    if !c.name.is_empty() {
        return c.name.clone();
    }
    let cut = |s: &str| {
        let s = s.replace('\n', " ");
        if s.chars().count() > 16 {
            format!("{}…", s.chars().take(16).collect::<String>())
        } else {
            s
        }
    };
    match &c.source {
        Source::Text(t) => cut(&t.text),
        Source::Cue(q) => cut(&q.text),
        Source::Sticker { name } | Source::Effect { name, .. } => name.clone(),
        Source::Template { template, .. } => template.clone(),
        s => s.path().map(|p| p.rsplit('/').next().unwrap_or(p).to_string()).unwrap_or_else(|| s.label().to_string()),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipInfo {
    pub id: Id,
    pub track: Id,
    pub track_index: usize,
    pub track_kind: TrackKind,
    pub kind: String,
    pub name: String,
    pub start: Us,
    pub end: Us,
}

pub fn clip_list(p: &Project) -> Vec<ClipInfo> {
    let mut out = Vec::new();
    for (ti, t) in p.tracks.iter().enumerate() {
        for c in &t.clips {
            out.push(ClipInfo {
                id: c.id.clone(),
                track: t.id.clone(),
                track_index: ti,
                track_kind: t.kind,
                kind: c.source.label().into(),
                name: display_name(c),
                start: c.start,
                end: c.end(),
            });
        }
    }
    out
}

pub fn snap_points(p: &Project, exclude: &[Id]) -> Vec<Us> {
    let mut v = vec![0];
    for c in p.tracks.iter().flat_map(|t| &t.clips).filter(|c| !exclude.contains(&c.id)) {
        v.extend([c.start, c.end()]);
    }
    v.extend(p.markers.iter().map(|m| m.at));
    v.sort();
    v.dedup();
    v
}


#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimPhase {
    #[default]
    In,
    Out,
    Loop,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimState {
    pub phase: AnimPhase,
    pub name: String,
    pub progress: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionSide {
    #[default]
    Outgoing,
    Incoming,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TransitionState {
    pub kind: String,
    pub progress: f64,
    pub side: TransitionSide,
    pub other: Id,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub track: Id,
    pub track_kind: TrackKind,
    pub clip: Id,
    pub source: Source,
    pub source_time: Us,
    pub local: Us,
    pub len: Us,
    pub visual: Visual,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_style: Option<TextStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<CaptionStyle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anims: Vec<AnimState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<TransitionState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mosaic: Vec<MaskRegion>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mosaic_cell: f64,
    #[serde(skip)]
    pub mask_fps: Option<f64>,
    #[serde(skip)]
    pub mask_scanned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steady: Option<([f64; 3], f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<(String, Us)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_points: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Layer>,
}

pub fn layers_at(p: &Project, t: Us) -> Vec<Layer> {
    layers_in(&p.tracks, t)
}

fn layers_in(tracks: &[Track], t: Us) -> Vec<Layer> {
    let mut out = Vec::new();
    for track in tracks.iter().filter(|x| x.kind.is_visual() && !x.hidden) {
        let clips = &track.clips;
        for (i, c) in clips.iter().enumerate() {
            if c.disabled {
                continue;
            }
            let into = c.transition.as_ref().filter(|_| i > 0).map(|tr| (tr, &clips[i - 1]));
            let out_of = clips.get(i + 1).and_then(|n| n.transition.as_ref().map(|tr| (tr, n)));
            let mut state = None;
            let mut visible = t >= c.start && t < c.end();
            if let Some((tr, prev)) = into {
                let (a, b) = (c.start - tr.duration / 2, c.start + (tr.duration - tr.duration / 2));
                if t >= a && t < b {
                    visible = true;
                    let progress = (t - a) as f64 / tr.duration.max(1) as f64;
                    state = Some(TransitionState { kind: tr.kind.clone(), progress, side: TransitionSide::Incoming, other: prev.id.clone() });
                }
            }
            if let Some((tr, next)) = out_of {
                let (a, b) = (c.end() - tr.duration / 2, c.end() + (tr.duration - tr.duration / 2));
                if t >= a && t < b && !next.disabled {
                    visible = true;
                    let progress = (t - a) as f64 / tr.duration.max(1) as f64;
                    state = Some(TransitionState { kind: tr.kind.clone(), progress, side: TransitionSide::Outgoing, other: next.id.clone() });
                }
            }
            if visible {
                out.push(layer_of(track, c, t, state));
            }
        }
    }
    out
}

pub fn clip_visible_span(track: &Track, idx: usize) -> Option<(Us, Us)> {
    if track.hidden || !track.kind.is_visual() {
        return None;
    }
    let c = track.clips.get(idx)?;
    if c.disabled || c.is_empty() {
        return None;
    }
    let into_pad = if idx > 0 {
        c.transition.as_ref().map_or(0, |tr| tr.duration / 2)
    } else {
        0
    };
    let out_pad = track
        .clips
        .get(idx + 1)
        .filter(|n| !n.disabled)
        .and_then(|n| n.transition.as_ref())
        .map_or(0, |tr| tr.duration - tr.duration / 2);
    let a = (c.start - into_pad).max(0);
    let b = c.end().saturating_add(out_pad);
    (b > a).then_some((a, b))
}

pub fn clip_visible_source_span(track: &Track, idx: usize) -> Option<(Us, Us)> {
    let (vis_a, vis_b) = clip_visible_span(track, idx)?;
    let c = &track.clips[idx];
    let ma = moment_ext(c, vis_a);
    let mb = moment_ext(c, vis_b);
    let from = c.src_in.min(ma).min(mb).max(0);
    let to = c.src_out.max(ma).max(mb);
    (to > from).then_some((from, to))
}

pub fn moment_ext(c: &Clip, t: Us) -> Us {
    if t >= c.start && t <= c.end() {
        return c.moment_at(t);
    }
    if !c.takes_speed() {
        let offset = t.saturating_sub(c.start);
        return if c.reverse { c.src_out.saturating_sub(offset) } else { c.src_in.saturating_add(offset) }.max(0);
    }
    let avg = c.src_len() as f64 / c.len().max(1) as f64;
    let view = if t < c.start { -(c.start.abs_diff(t) as f64 * avg) } else { c.src_len() as f64 + (t - c.end()) as f64 * avg };
    let m = if c.reverse { c.src_out as f64 - view } else { c.src_in as f64 + view };
    let (lo, hi) = match c.source.duration() {
        Some(d) => (0, d.max(c.src_out)),
        None => (c.src_in, c.src_out),
    };
    (m.round() as Us).clamp(lo, hi)
}

pub fn time_of_moment_ext(c: &Clip, m: Us) -> Us {
    if let Some(t) = c.time_of_moment(m) {
        return t;
    }
    if !c.takes_speed() {
        let offset = if c.reverse { c.src_out.saturating_sub(m) } else { m.saturating_sub(c.src_in) };
        return c.start.saturating_add(offset).max(0);
    }
    let view = if c.reverse { c.src_out.saturating_sub(m) as f64 } else { m.saturating_sub(c.src_in) as f64 };
    let inv_avg = c.len().max(1) as f64 / c.src_len().max(1) as f64;
    let t = if view < 0.0 {
        c.start - (-view * inv_avg).round() as Us
    } else {
        c.end().saturating_add(((view - c.src_len() as f64) * inv_avg).round() as Us)
    };
    t.max(0)
}

pub fn mask_moment(c: &Clip, m: Us) -> Us {
    match c.source {
        Source::Freeze { at, .. } => at,
        _ => m,
    }
}

pub fn mask_regions(c: &Clip, m: Us, clamp: bool) -> Option<&[MaskRegion]> {
    let f = c.face_mask.as_ref()?;
    if let Source::Video { duration, .. } = c.source {
        return f.regions_for_frame(video_frame(m, f.fps, duration), duration, clamp);
    }
    let m = mask_moment(c, m);
    if f.covers(m) {
        Some(f.at(m))
    } else {
        clamp.then(|| f.at_clamped(m))
    }
}

fn layer_of(track: &Track, c: &Clip, t: Us, transition: Option<TransitionState>) -> Layer {
    let m = moment_ext(c, t);
    let mut visual = c.visual.clone();
    if !c.keyframes.is_empty() {
        let mut work = Clip { visual, ..Default::default() };
        for (prop, keys) in &c.keyframes {
            if *prop == Prop::Volume {
                continue;
            }
            if let (Some(v), Some(slot)) = (sample(keys, m, *prop), prop.slot(&mut work)) {
                *slot = v;
            }
        }
        visual = work.visual;
    }
    let (len, local) = (c.len(), t - c.start);
    let mut text_style = None;
    let mut caption = None;
    match &c.source {
        Source::Text(tc) => text_style = Some(tc.style.clone()),
        Source::Cue(_) => {
            let cs = c.caption_style.as_ref().or(track.caption_style.as_ref()).cloned().unwrap_or_default();
            text_style = Some(cs.text.clone());
            if visual.transform == Transform::default() {
                visual.transform = cs.transform.clone();
            }
            if visual.anim == Animations::default() {
                visual.anim = cs.anim.clone();
            }
            caption = Some(cs);
        }
        _ => {}
    }
    let mut anims = Vec::new();
    let a = &visual.anim;
    if let Some(x) = a.enter.as_ref().filter(|x| local < x.duration) {
        anims.push(AnimState { phase: AnimPhase::In, name: x.name.clone(), progress: local.max(0) as f64 / x.duration.max(1) as f64 });
    }
    if let Some(x) = a.exit.as_ref().filter(|x| len - local <= x.duration) {
        anims.push(AnimState { phase: AnimPhase::Out, name: x.name.clone(), progress: ((local - (len - x.duration)) as f64 / x.duration.max(1) as f64).min(1.0) });
    }
    if let Some(x) = a.looped.as_ref().filter(|x| x.duration > 0) {
        anims.push(AnimState { phase: AnimPhase::Loop, name: x.name.clone(), progress: local.rem_euclid(x.duration) as f64 / x.duration as f64 });
    }
    let (source, children) = match &c.source {
        Source::Compound { tracks } => (Source::Compound { tracks: Vec::new() }, layers_in(tracks, m)),
        s => (s.clone(), Vec::new()),
    };
    let matte = if visual.effects.iter().any(|e| e.name == "cutout") { crate::model::matte_at(&c.matte, m) } else { None };
    let in_tr_handle = transition.is_some() && (t < c.start || t >= c.end());
    let scanned = mask_regions(c, m, false);
    let mosaic = scanned.or_else(|| if in_tr_handle { mask_regions(c, m, true) } else { None }).unwrap_or_default().to_vec();
    Layer {
        track: track.id.clone(),
        track_kind: track.kind,
        clip: c.id.clone(),
        source,
        source_time: m,
        local,
        len,
        visual,
        text_style,
        caption,
        anims,
        transition,
        mosaic,
        mosaic_cell: c.face_mask.as_ref().map_or(0.0, |f| f.cell),
        mask_fps: c.face_mask.as_ref().filter(|_| matches!(c.source, Source::Video { .. } | Source::Freeze { .. })).map(|f| f.fps),
        mask_scanned: scanned.is_some(),
        steady: c.steady.as_ref().map(|s| (s.at(m), s.zoom)),
        matte,
        face_points: c.face_points.clone().filter(|_| visual_has(&c.visual, "reshape") || visual_has(&c.visual, "beauty")),
        children,
    }
}

fn visual_has(v: &Visual, effect: &str) -> bool {
    v.effects.iter().any(|e| e.name == effect)
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}


pub fn track_audible(p: &Project, track: &Track) -> bool {
    let solo = p.tracks.iter().any(|t| t.solo);
    !track.hidden && !track.muted && (!solo || track.solo)
}

pub fn volume_at(c: &Clip, t: Us) -> f64 {
    if t < c.start || t >= c.end() || c.disabled || c.audio.muted {
        return 0.0;
    }
    let level = c.keyframes.get(&Prop::Volume).and_then(|k| sample(k, c.moment_at(t), Prop::Volume)).unwrap_or(1.0);
    c.audio.volume * level * fade_gain((t - c.start) as f64, c.len() as f64, c.audio.fade_in, c.audio.fade_out)
}

pub fn fade_gain(local: f64, length: f64, fade_in: Us, fade_out: Us) -> f64 {
    let (fi, fo) = (fade_in.max(0) as f64, fade_out.max(0) as f64);
    if length <= 0.0 || (fi <= 0.0 && fo <= 0.0) {
        return 1.0;
    }
    let k = if fi + fo > length { length / (fi + fo) } else { 1.0 };
    let mut g: f64 = 1.0;
    if fi > 0.0 {
        g = g.min(local / (fi * k));
    }
    if fo > 0.0 {
        g = g.min((length - local) / (fo * k));
    }
    g.clamp(0.0, 1.0)
}


pub fn brief(p: &Project) -> String {
    use std::fmt::Write;
    let s = &p.stage;
    let onoff = |b| if b { "开" } else { "关" };
    let mut o = String::new();
    let _ = writeln!(
        o,
        "草稿「{}」{}x{} {:.2}fps 时长 {}，磁吸{}，联动{}。时间单位：微秒（1 秒 = 1000000），下面显示成秒。",
        p.name,
        s.width,
        s.height,
        s.fps.as_f64(),
        fmt_time(duration(p)),
        onoff(p.settings.magnet),
        onoff(p.settings.linkage)
    );
    if p.timelines.len() > 1 {
        let all: Vec<String> = p.timelines.iter().map(|t| format!("{}「{}」{}", t.id, t.name, if t.body.is_none() { "（眼前这条）" } else { "" })).collect();
        let _ = writeln!(
            o,
            "这个草稿有 {} 条时间线：{}。下面写的、改的、导出的都是眼前这条；换一条用 switch_timeline {{timeline}}，新建 add_timeline、复制 duplicate_timeline、改名 rename_timeline、删 remove_timeline、放进眼前这条 nest_timeline {{timeline,at}}。",
            p.timelines.len(),
            all.join("、")
        );
    }
    let _ = writeln!(o, "轨道从上到下：");
    for (ti, t) in p.tracks.iter().enumerate().rev() {
        let mut flags = Vec::new();
        for (on, name) in [(t.locked, "锁"), (t.hidden, "隐藏"), (t.muted, "静音"), (t.solo, "独奏")] {
            if on {
                flags.push(name);
            }
        }
        let _ = writeln!(o, "[{}] {}（{}轨{}）{} 个片段", t.id, t.display_name(ti), t.kind.label(), if flags.is_empty() { String::new() } else { format!("，{}", flags.join("、")) }, t.clips.len());
        for c in &t.clips {
            let mut extra = Vec::new();
            if let Some(path) = c.source.path() {
                if c.takes_speed() {
                    extra.push(format!("{path} {}–{}", fmt_time(c.src_in), fmt_time(c.src_out)));
                } else {
                    extra.push(path.to_string());
                }
            }
            match &c.speed {
                Speed::Constant(x) if *x != 1.0 && c.takes_speed() => extra.push(format!("{x}倍速")),
                Speed::Curve(_) if c.takes_speed() => extra.push("曲线变速".into()),
                _ => {}
            }
            for (on, name) in [(c.reverse, "倒放"), (c.disabled, "停用")] {
                if on {
                    extra.push(name.into());
                }
            }
            if let Some(tr) = &c.transition {
                extra.push(format!("转场{} {}", tr.kind, fmt_time(tr.duration)));
            }
            if let Some(l) = &c.link {
                extra.push(format!("编组{l}"));
            }
            if let Some(tl) = &c.timeline {
                extra.push(format!("放的是时间线 {tl}"));
            }
            if !c.keyframes.is_empty() {
                extra.push("有关键帧".into());
            }
            if let Source::Cue(q) = &c.source {
                if let Some(sec) = &q.second {
                    extra.push(format!("第二行「{sec}」"));
                }
            }
            let shown = match &c.source {
                Source::Text(x) => format!("「{}」", x.text.replace('\n', " ")),
                Source::Cue(x) => format!("「{}」", x.text.replace('\n', " ")),
                _ => display_name(c),
            };
            let _ = writeln!(
                o,
                "  {} {}–{} {} {}{}",
                c.id,
                fmt_time(c.start),
                fmt_time(c.end()),
                c.source.label(),
                shown,
                if extra.is_empty() { String::new() } else { format!("（{}）", extra.join("，")) }
            );
        }
    }
    if !p.markers.is_empty() {
        let list: Vec<String> = p.markers.iter().map(|m| format!("{} {} {}", m.id, fmt_time(m.at), m.label)).collect();
        let _ = writeln!(o, "标记：{}", list.join("；"));
    }
    o
}
