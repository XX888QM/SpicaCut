
use crate::error::{Error, Result};
use crate::keyframe::{Keyframe, Prop};
use crate::model::*;
use crate::ops::{CueInput, Edge, Op};
use crate::speed::{curve_len_bounds, curve_points_valid, curve_src_bounds, normalize_curve, SPEED_MAX, SPEED_MIN};
use crate::time::{fmt_time, Us};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const TOUCH: Us = 1_000;
const SLACK: Us = 2;
const ROUND: Us = 10;

pub(crate) type Ids = HashSet<Id>;

fn time_overflow() -> Error {
    Error::invalid("时间超出可表示范围")
}

pub const CLIP_FIXED: [&str; 8] = ["/id", "/start", "/src_in", "/src_out", "/speed", "/link", "/reverse", "/timeline"];
pub const TRACK_FIXED: [&str; 3] = ["/id", "/clips", "/kind"];
pub const PROJECT_FIXED: [&str; 4] = ["/tracks", "/version", "/next_id", "/timelines"];


fn tidx(p: &Project, id: &Id) -> Result<usize> {
    p.tracks.iter().position(|t| &t.id == id).ok_or_else(|| Error::not_found(format!("找不到轨道 {id}")))
}

pub(crate) fn locate(p: &Project, id: &Id) -> Result<(usize, usize)> {
    for (ti, t) in p.tracks.iter().enumerate() {
        if let Some(ci) = t.clips.iter().position(|c| &c.id == id) {
            return Ok((ti, ci));
        }
    }
    Err(Error::not_found(format!("找不到片段 {id}")))
}

fn clip<'a>(p: &'a Project, id: &Id) -> Result<&'a Clip> {
    let (t, c) = locate(p, id)?;
    Ok(&p.tracks[t].clips[c])
}

fn clip_mut<'a>(p: &'a mut Project, id: &Id) -> Result<&'a mut Clip> {
    let (t, c) = locate(p, id)?;
    unlocked(p, t)?;
    Ok(&mut p.tracks[t].clips[c])
}

fn tname(p: &Project, ti: usize) -> String {
    p.tracks[ti].display_name(ti)
}

pub(crate) fn unlocked(p: &Project, ti: usize) -> Result<()> {
    if p.tracks[ti].locked {
        Err(Error::locked(format!("轨道「{}」锁着，先解锁再改", tname(p, ti))))
    } else {
        Ok(())
    }
}

pub fn main_index(p: &Project) -> Option<usize> {
    p.tracks.iter().position(|t| t.main)
}

fn magnet_on(p: &Project, ti: usize) -> bool {
    p.settings.magnet && main_index(p) == Some(ti) && !p.tracks[ti].locked
}

pub(crate) fn collect_ids(tracks: &[Track], out: &mut Ids) {
    for t in tracks {
        out.insert(t.id.clone());
        for c in &t.clips {
            out.insert(c.id.clone());
            if let Some(l) = &c.link {
                out.insert(l.clone());
            }
            if let Source::Compound { tracks } = &c.source {
                collect_ids(tracks, out);
            }
        }
    }
}

pub(crate) fn all_ids(p: &Project) -> Ids {
    let mut out = Ids::new();
    collect_ids(&p.tracks, &mut out);
    out.extend(p.markers.iter().map(|m| m.id.clone()));
    for t in &p.timelines {
        out.insert(t.id.clone());
        if let Some(b) = &t.body {
            collect_ids(&b.tracks, &mut out);
            out.extend(b.markers.iter().map(|m| m.id.clone()));
        }
    }
    out
}

pub(crate) fn fresh_id(p: &mut Project, prefix: &str) -> Result<Id> {
    let taken = all_ids(p);
    next_free_id(&mut p.next_id, &taken, prefix)
}

pub(crate) fn next_free_id(n: &mut u64, taken: &Ids, prefix: &str) -> Result<Id> {
    loop {
        *n = n.checked_add(1).ok_or_else(|| Error::invalid("草稿编号已用完"))?;
        let id = Id(format!("{prefix}{n}"));
        if !taken.contains(&id) {
            return Ok(id);
        }
    }
}

pub(crate) fn take_id(p: &mut Project, given: Option<&Id>, prefix: &str, created: &mut Vec<Id>) -> Result<Id> {
    let id = match given.filter(|g| !g.0.is_empty()) {
        Some(g) if all_ids(p).contains(g) => return Err(Error::invalid(format!("id {g} 已经有了，换一个或者不填让程序起"))),
        Some(g) => g.clone(),
        None => fresh_id(p, prefix)?,
    };
    created.push(id.clone());
    Ok(id)
}

fn group(p: &Project, id: &Id) -> Result<Vec<Id>> {
    let c = clip(p, id)?;
    let mut out = vec![id.clone()];
    if let Some(l) = &c.link {
        for t in &p.tracks {
            out.extend(t.clips.iter().filter(|x| x.link.as_ref() == Some(l) && &x.id != id).map(|x| x.id.clone()));
        }
    }
    Ok(out)
}

fn sort_track(t: &mut Track) {
    t.clips.sort_by_key(|c| c.start);
}

fn yield_overlaps(t: &mut Track) -> Result<()> {
    sort_track(t);
    for i in 1..t.clips.len() {
        let over = t.clips[i - 1].end().saturating_sub(t.clips[i].start);
        if over > 0 && over <= ROUND {
            let at = t.clips[i].start;
            trim_seam(&mut t.clips[i - 1], Edge::End, at, None)?;
        }
    }
    Ok(())
}

fn span(c: &Clip) -> String {
    format!("{}–{}", fmt_time(c.start), fmt_time(c.end()))
}

fn blocker<'a>(t: &'a Track, s: Us, e: Us, skip: &Ids) -> Option<&'a Clip> {
    t.clips.iter().find(|c| !skip.contains(&c.id) && c.start < e.saturating_sub(SLACK) && c.end() > s.saturating_add(SLACK))
}

fn ensure_fits(p: &Project, ti: usize, s: Us, e: Us, skip: &Ids) -> Result<()> {
    match blocker(&p.tracks[ti], s, e, skip) {
        Some(b) => Err(Error::overlap(format!(
            "「{}」{}–{} 被片段 {}（{}）占着，放不下；换个位置、换条轨道，或者用插入（insert_clip）",
            tname(p, ti),
            fmt_time(s),
            fmt_time(e),
            b.id,
            span(b)
        ))),
        None => Ok(()),
    }
}

fn ripple(t: &mut Track, point: Us, delta: Us, skip: &Ids) -> Result<()> {
    for c in t.clips.iter_mut().filter(|c| !skip.contains(&c.id) && c.start >= point) {
        c.start = c.start.checked_add(delta).ok_or_else(time_overflow)?;
    }
    Ok(())
}

fn pack_main(p: &mut Project, special: Option<(&Id, Us)>) {
    let Some(mi) = main_index(p) else { return };
    if !p.settings.magnet || p.tracks[mi].locked {
        return;
    }
    let clips = &mut p.tracks[mi].clips;
    clips.sort_by_key(|c| match special {
        Some((id, t)) if &c.id == id => (2 * t as i128, 0),
        _ => (c.start as i128 + c.end() as i128, 1),
    });
    let mut at = 0;
    for c in clips.iter_mut() {
        c.start = at;
        at = c.end();
    }
}


enum Ride {
    On { host: Id, at: Us },
    End { offset: Us },
    Lead { lead: Id, offset: Us },
}

fn host_of(main: &Track, start: Us) -> Option<&Clip> {
    main.clips.iter().find(|c| start >= c.start.saturating_sub(TOUCH) && start < c.end().saturating_sub(TOUCH))
}

fn rides_on(main: &Track, s: Us, e: Us) -> bool {
    host_of(main, s).is_some()
        && main.clips.iter().flat_map(|c| [c.start, c.end()]).collect::<HashSet<_>>().into_iter().filter(|&cut| cut > s.saturating_add(TOUCH) && cut < e.saturating_sub(TOUCH)).count() <= 1
}

fn rides_of(p: &Project, skip: &Ids) -> Vec<(Id, Ride)> {
    let mut out = Vec::new();
    let Some(mi) = main_index(p) else { return out };
    let main = &p.tracks[mi];
    if !p.settings.linkage || main.locked {
        return out;
    }
    let end = main.clips.iter().map(|c| c.end()).max();
    let frame = p.stage.fps.frame_us();
    let ride_of = |c: &Clip| -> Option<Ride> {
        if rides_on(main, c.start, c.end()) {
            let h = host_of(main, c.start)?;
            return Some(Ride::On { host: h.id.clone(), at: h.moment_at(c.start) });
        }
        end.filter(|e| c.start.abs_diff(*e) <= frame as u64).map(|e| Ride::End { offset: c.start - e })
    };
    let mut groups: HashMap<&Id, Vec<(usize, &Clip)>> = HashMap::new();
    for (ti, t) in p.tracks.iter().enumerate() {
        for c in &t.clips {
            if let Some(l) = &c.link {
                groups.entry(l).or_default().push((ti, c));
            }
        }
    }
    for (ti, t) in p.tracks.iter().enumerate() {
        if ti == mi || t.locked {
            continue;
        }
        for c in t.clips.iter().filter(|c| !skip.contains(&c.id)) {
            let g = c.link.as_ref().and_then(|l| groups.get(l)).filter(|g| g.len() >= 2);
            match g {
                Some(g) if !g.iter().any(|(gt, gc)| *gt == mi || skip.contains(&gc.id)) => {
                    if g.iter().any(|(gt, _)| p.tracks[*gt].locked) {
                        continue;
                    }
                    let lead = g.iter().map(|x| x.1).max_by_key(|x| (x.len(), -x.start)).unwrap_or(c);
                    if lead.id == c.id {
                        out.extend(ride_of(c).map(|r| (c.id.clone(), r)));
                    } else {
                        out.push((c.id.clone(), Ride::Lead { lead: lead.id.clone(), offset: c.start - lead.start }));
                    }
                }
                _ => out.extend(ride_of(c).map(|r| (c.id.clone(), r))),
            }
        }
    }
    out
}

fn skip_tracks(p: &Project, skip: &mut Ids, tracks: impl IntoIterator<Item = usize>) {
    let mi = main_index(p);
    for ti in tracks {
        if Some(ti) != mi {
            skip.extend(p.tracks[ti].clips.iter().map(|c| c.id.clone()));
        }
    }
}

fn remove_clip(p: &mut Project, id: &Id) {
    if let Ok((t, c)) = locate(p, id) {
        p.tracks[t].clips.remove(c);
    }
}

fn carry(p: &mut Project, rides: Vec<(Id, Ride)>, deleted: &Ids, split: &HashMap<Id, Id>, created: &mut Vec<Id>) -> Result<()> {
    if rides.is_empty() {
        return Ok(());
    }
    let main_end = main_index(p).and_then(|m| p.tracks[m].clips.iter().map(|c| c.end()).max());
    let mut moved = Ids::new();
    let mut dropped = Ids::new();
    let put = |p: &mut Project, id: &Id, to: Us, moved: &mut Ids| {
        if let Ok((t, c)) = locate(p, id) {
            let c = &mut p.tracks[t].clips[c];
            if c.start != to.max(0) {
                c.start = to.max(0);
                moved.insert(id.clone());
            }
        }
    };
    for (id, ride) in &rides {
        let Ok((ti, _)) = locate(p, id) else { continue };
        let to = match ride {
            Ride::On { host, at } => {
                let pieces: Vec<&Clip> = [Some(host), split.get(host)].into_iter().flatten().filter_map(|h| clip(p, h).ok()).collect();
                if pieces.is_empty() {
                    if deleted.contains(host) && p.tracks[ti].kind.is_visual() {
                        remove_clip(p, id);
                        dropped.insert(id.clone());
                    }
                    continue;
                }
                pieces.iter().find_map(|h| h.time_of_moment(*at).filter(|&t| t >= h.start && t < h.end().saturating_add(TOUCH)))
            }
            Ride::End { offset } => main_end.map(|e| e.checked_add(*offset).ok_or_else(time_overflow)).transpose()?,
            Ride::Lead { .. } => continue,
        };
        if let Some(to) = to {
            put(p, id, to, &mut moved);
        }
    }
    for (id, ride) in &rides {
        if let Ride::Lead { lead, offset } = ride {
            if dropped.contains(lead) {
                remove_clip(p, id);
            } else if let Ok(l) = clip(p, lead) {
                let to = l.start.checked_add(*offset).ok_or_else(time_overflow)?;
                put(p, id, to, &mut moved);
            }
        }
    }
    settle(p, &moved, created)
}

fn settle(p: &mut Project, moved: &Ids, created: &mut Vec<Id>) -> Result<()> {
    if moved.is_empty() {
        return Ok(());
    }
    let mi = main_index(p);
    let mut ti = 0;
    while ti < p.tracks.len() {
        if Some(ti) != mi && !p.tracks[ti].locked {
            sort_track(&mut p.tracks[ti]);
            let mut kept: Vec<Clip> = Vec::new();
            let mut out = Vec::new();
            for c in std::mem::take(&mut p.tracks[ti].clips) {
                let hits: Vec<usize> = (0..kept.len()).filter(|&k| kept[k].start < c.end().saturating_sub(SLACK) && kept[k].end() > c.start.saturating_add(SLACK)).collect();
                if hits.is_empty() {
                    kept.push(c);
                } else if moved.contains(&c.id) {
                    out.push(c);
                } else {
                    for &h in hits.iter().rev() {
                        if moved.contains(&kept[h].id) {
                            out.push(kept.remove(h));
                        }
                    }
                    kept.push(c);
                }
            }
            p.tracks[ti].clips = kept;
            for c in out {
                relocate(p, ti, c, created)?;
            }
        }
        ti += 1;
    }
    Ok(())
}

fn relocate(p: &mut Project, from: usize, c: Clip, created: &mut Vec<Id>) -> Result<()> {
    let kind = p.tracks[from].kind;
    let mi = main_index(p);
    let none = Ids::new();
    let best = (0..p.tracks.len())
        .filter(|&i| i != from && Some(i) != mi && !p.tracks[i].locked && p.tracks[i].kind == kind && blocker(&p.tracks[i], c.start, c.end(), &none).is_none())
        .min_by_key(|&i| ((i as isize - from as isize).abs(), i < from));
    match best {
        Some(i) => {
            p.tracks[i].clips.push(c);
            sort_track(&mut p.tracks[i]);
        }
        None => {
            let id = take_id(p, None, "t", created)?;
            let mut t = Track::new(id, kind);
            t.caption_style = p.tracks[from].caption_style.clone();
            t.clips.push(c);
            p.tracks.insert(from + 1, t);
        }
    }
    Ok(())
}


fn home_kind(s: &Source) -> TrackKind {
    match s {
        Source::Text(_) => TrackKind::Text,
        Source::Sticker { .. } => TrackKind::Sticker,
        Source::Effect { .. } => TrackKind::Effect,
        Source::Audio { .. } => TrackKind::Audio,
        Source::Cue(_) => TrackKind::Caption,
        _ => TrackKind::Video,
    }
}

fn dest_track(p: &mut Project, pref: Option<&Id>, c: &Clip, created: &mut Vec<Id>) -> Result<Id> {
    let none = Ids::new();
    let pi = pref.and_then(|id| p.tracks.iter().position(|t| &t.id == id));
    if let Some(i) = pi {
        let t = &p.tracks[i];
        if !t.locked && t.kind.accepts(&c.source) && (magnet_on(p, i) || blocker(t, c.start, c.end(), &none).is_none()) {
            return Ok(t.id.clone());
        }
    }
    let want = pi.map(|i| p.tracks[i].kind).filter(|k| k.accepts(&c.source)).unwrap_or_else(|| home_kind(&c.source));
    let from = pi.unwrap_or(p.tracks.len()) as isize;
    let best = (0..p.tracks.len())
        .filter(|&i| {
            let t = &p.tracks[i];
            !t.main && !t.locked && t.kind == want && blocker(t, c.start, c.end(), &none).is_none()
        })
        .min_by_key(|&i| ((i as isize - from).abs(), (i as isize) < from));
    if let Some(i) = best {
        return Ok(p.tracks[i].id.clone());
    }
    let at = pi.map_or(p.tracks.len(), |i| i + 1);
    apply_one(p, &Op::AddTrack { kind: want, at: Some(at), name: String::new(), id: None }, created)?;
    let style = pi.filter(|&i| p.tracks[i].kind == want).and_then(|i| p.tracks[i].caption_style.clone());
    let t = &mut p.tracks[at];
    if style.is_some() {
        t.caption_style = style;
    }
    Ok(t.id.clone())
}

fn reid_inside(p: &mut Project, s: &mut Source) -> Result<HashMap<Id, Id>> {
    if let Source::Compound { tracks } = s {
        return crate::timelines::reid(p, tracks, &mut [], None);
    }
    Ok(HashMap::new())
}

fn paste_clips(p: &mut Project, copies: Vec<(Id, Clip)>, at: Us, created: &mut Vec<Id>) -> Result<()> {
    let Some(s0) = copies.iter().map(|c| c.1.start).min() else {
        return Err(Error::invalid("剪贴板是空的，先复制片段"));
    };
    if at < 0 {
        return Err(Error::invalid("不能粘到 0 秒之前"));
    }
    let mut count: HashMap<Id, usize> = HashMap::new();
    for l in copies.iter().filter_map(|c| c.1.link.clone()) {
        *count.entry(l).or_default() += 1;
    }
    let mut groups: HashMap<Id, Id> = HashMap::new();
    let mut items = Vec::new();
    let mut new_groups = Vec::new();
    let mut copied = HashMap::new();
    for (pref, mut c) in copies {
        let source = (p.meta.contains_key("duck") && clip(p, &c.id).is_ok_and(|original| original == &c)).then(|| c.id.clone());
        c.id = Id::default();
        c.start = c.start.checked_sub(s0).and_then(|offset| at.checked_add(offset)).ok_or_else(time_overflow)?;
        c.link = match c.link.take() {
            Some(l) if count[&l] > 1 => Some(match groups.get(&l) {
                Some(g) => g.clone(),
                None => {
                    let g = take_id(p, None, "g", &mut new_groups)?;
                    groups.insert(l, g.clone());
                    g
                }
            }),
            _ => None,
        };
        let inner = reid_inside(p, &mut c.source)?;
        if source.is_some() && c.timeline.is_none() {
            copied.extend(inner);
        }
        let on_main = p.tracks.iter().position(|t| t.id == pref).is_some_and(|i| magnet_on(p, i) && p.tracks[i].kind.accepts(&c.source));
        items.push((!on_main, pref, c, source));
    }
    items.sort_by_key(|(later, _, c, _)| (*later, c.start));
    let mut shift: Option<Us> = None;
    for (later, pref, mut c, source) in items {
        let want = c.start;
        c.start = c.start.checked_add(shift.unwrap_or(0)).ok_or_else(time_overflow)?.max(0);
        let track = dest_track(p, Some(&pref), &c, created)?;
        apply_one(p, &Op::AddClip { track, clip: c }, created)?;
        if let (Some(old), Some(new)) = (source, created.last()) {
            copied.insert(old, new.clone());
        }
        if !later && shift.is_none() {
            let id = created.last().cloned().unwrap_or_default();
            shift = Some(clip(p, &id)?.start - want);
        }
    }
    copy_duck(p, &copied);
    created.extend(new_groups);
    Ok(())
}


fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| same(p, q))),
        _ => a == b,
    }
}

fn set_json<T: Serialize + DeserializeOwned + PartialEq + Send>(target: &mut T, path: &str, value: &Value, what: &str) -> Result<()> {
    let depth = crate::io::value_depth(value, path.matches('/').count())?;
    let base = serde_json::to_value(&*target).map_err(|e| Error::invalid(e.to_string()))?;
    let depth = depth.max(crate::io::value_depth(&base, 0)?);
    crate::io::with_stack(depth, || set_value(target, base, path, value, what))
}

fn set_value<T: Serialize + DeserializeOwned + PartialEq>(target: &mut T, base: Value, path: &str, value: &Value, what: &str) -> Result<()> {
    let bad = || Error::invalid(format!("{what}没有 {path} 这个属性（路径像 /visual/opacity 这样写）"));
    let (parent, key) = path.rsplit_once('/').filter(|_| path.starts_with('/') && path.len() > 1).ok_or_else(bad)?;
    let key = key.replace("~1", "/").replace("~0", "~");
    let put = |x: &Value| -> Result<Value> {
        let mut v = base.clone();
        let mut node = &mut v;
        for seg in parent.split('/').skip(1) {
            let seg = seg.replace("~1", "/").replace("~0", "~");
            node = match node {
                Value::Object(m) => m.entry(seg).or_insert_with(|| Value::Object(Default::default())),
                Value::Array(a) => seg.parse::<usize>().ok().and_then(|i| a.get_mut(i)).ok_or_else(bad)?,
                _ => return Err(bad()),
            };
        }
        match node {
            Value::Object(m) => {
                m.insert(key.clone(), x.clone());
            }
            Value::Array(a) => {
                let i: usize = key.parse().map_err(|_| bad())?;
                match i.cmp(&a.len()) {
                    std::cmp::Ordering::Less => a[i] = x.clone(),
                    std::cmp::Ordering::Equal => a.push(x.clone()),
                    std::cmp::Ordering::Greater => return Err(bad()),
                }
            }
            _ => return Err(bad()),
        }
        Ok(v)
    };
    let input = put(value)?;
    let next = T::deserialize(&input).map_err(|e| Error::invalid(format!("{what}的 {path} 不能设成 {value}：{e}")))?;
    if value.is_object() || value.is_array() {
        crate::ops::check_input(&input, &next, path)?;
    }
    if next == *target {
        let known = base.pointer(path).is_some_and(|h| same(h, value)) || put(&json!([[["~"]]])).is_ok_and(|w| serde_json::from_value::<T>(w).is_err());
        return if known { Ok(()) } else { Err(bad()) };
    }
    *target = next;
    Ok(())
}


pub(crate) fn normalize(p: &mut Project) {
    for t in &mut p.tracks {
        sort_track(t);
        for i in 0..t.clips.len() {
            if i > 0 {
                let prev_end = t.clips[i - 1].end();
                if t.clips[i].start < prev_end && prev_end.abs_diff(t.clips[i].start) <= SLACK as u64 {
                    t.clips[i].start = prev_end;
                }
            }
            let prev = (i > 0).then(|| (t.clips[i - 1].end(), t.clips[i - 1].len()));
            let c = &mut t.clips[i];
            let len = c.len().max(0);
            c.audio.fade_in = c.audio.fade_in.clamp(0, len);
            c.audio.fade_out = c.audio.fade_out.clamp(0, len);
            c.keyframes.retain(|_, k| !k.is_empty());
            for k in c.keyframes.values_mut() {
                k.sort_by_key(|k| k.at);
            }
            let ok = t.kind == TrackKind::Video && prev.is_some_and(|(e, _)| e == c.start);
            match (&mut c.transition, prev) {
                (Some(tr), Some((_, plen))) if ok => tr.duration = tr.duration.min(plen).min(len),
                _ => c.transition = None,
            }
            if c.transition.as_ref().is_some_and(|tr| tr.duration <= 0) {
                c.transition = None;
            }
        }
    }
    p.markers.sort_by_key(|m| m.at);
}

fn check_text(style: &TextStyle) -> Result<()> {
    if !(style.size > 0.0 && style.size.is_finite()) {
        return Err(Error::invalid("字号要大于 0"));
    }
    if !(100..=900).contains(&style.weight) {
        return Err(Error::invalid("字重要在 100–900 之间"));
    }
    Ok(())
}

fn check_caption(style: &CaptionStyle) -> Result<()> {
    check_text(&style.text)?;
    if let Some(second) = &style.second {
        check_text(second)?;
    }
    if [style.transform.scale_x, style.transform.scale_y].iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return Err(Error::invalid("字幕缩放要大于 0"));
    }
    if style.max_width.is_some_and(|w| !(w > 0.0 && w <= 1.0)) {
        return Err(Error::invalid("字幕换行宽度要大于 0 且不超过 1"));
    }
    Ok(())
}

fn repair_text(style: &mut TextStyle) {
    if !(style.size > 0.0 && style.size.is_finite()) {
        style.size = TextStyle::default().size;
    }
    style.weight = style.weight.clamp(100, 900);
}

fn repair_width(width: &mut Option<f64>) {
    *width = width.filter(|w| w.is_finite() && *w > 0.0).map(|w| w.min(1.0));
}

fn repair_caption(style: &mut CaptionStyle) {
    repair_text(&mut style.text);
    if let Some(second) = &mut style.second {
        repair_text(second);
    }
    for v in [&mut style.transform.scale_x, &mut style.transform.scale_y] {
        if !(v.is_finite() && *v > 0.0) {
            *v = 1.0;
        }
    }
    repair_width(&mut style.max_width);
}

pub(crate) fn repair_styles(tracks: &mut [Track]) {
    for t in tracks {
        if let Some(style) = &mut t.caption_style {
            repair_caption(style);
        }
        for c in &mut t.clips {
            if let Some(style) = &mut c.caption_style {
                repair_caption(style);
            }
            match &mut c.source {
                Source::Text(text) => {
                    repair_text(&mut text.style);
                    repair_width(&mut text.max_width);
                }
                Source::Compound { tracks } => repair_styles(tracks),
                _ => {}
            }
        }
    }
}

fn check_clip(c: &Clip, kind: TrackKind) -> Result<()> {
    let bad = |m: String| Err(Error::invalid(format!("片段 {}：{m}", c.id)));
    if !kind.accepts(&c.source) {
        return bad(format!("{}轨上不能放{}", kind.label(), c.source.label()));
    }
    if c.start < 0 {
        return bad("不能放到 0 秒之前".into());
    }
    if c.src_in >= c.src_out {
        return bad("入点要早于出点".into());
    }
    if c.takes_speed() {
        if c.src_in < 0 {
            return bad("入点不能小于 0".into());
        }
        if let Some(d) = c.source.duration().filter(|_| !matches!(c.source, Source::Compound { .. })) {
            if c.src_out > d.saturating_add(SLACK) {
                return bad(format!("素材只有 {}，出点 {} 超了", fmt_time(d), fmt_time(c.src_out)));
            }
        }
        match &c.speed {
            Speed::Constant(s) if !(SPEED_MIN..=SPEED_MAX).contains(s) => return bad(format!("倍速 {s} 不行，要在 0.1–100 之间")),
            Speed::Curve(pts) if pts.len() < 2 || pts[0][0] != 0.0 || pts[pts.len() - 1][0] != 1.0 => {
                return bad("曲线变速的点要从 0 到 1".into())
            }
            Speed::Curve(pts) if !curve_points_valid(pts) => {
                return bad("曲线变速的点要按 0 到 1 排列，倍速要在 0.1–10 之间".into())
            }
            _ => {}
        }
    }
    let len = c.len();
    if c.src_out.checked_sub(c.src_in).is_none() || c.start.checked_add(len).is_none()
        || (len == Us::MAX && c.takes_speed() && !c.speed.is_normal())
    {
        return Err(time_overflow());
    }
    if len <= 0 {
        return bad("太短了".into());
    }
    let v = &c.visual;
    if !(0.0..=1.0).contains(&v.opacity) {
        return bad("不透明度要在 0–1 之间".into());
    }
    if v.effects.iter().any(|e| e.name == "cutout" && e.params.get("mode").is_some_and(|m| m.fract() != 0.0 || !(0.0..=4.0).contains(m))) {
        return bad("抠像模式要填 0 到 4 的整数".into());
    }
    if [&v.stroke, &v.mask_stroke].into_iter().flatten().any(|s| !(0.0..=1000.0).contains(&s.width)) {
        return bad("描边宽度要在 0–1000 像素之间".into());
    }
    if v.fade.as_ref().is_some_and(|f| !(0.5..=50.0).contains(&f.size)) {
        return bad("边缘羽化要在 0.5%–50% 之间".into());
    }
    if [Some(v.backdrop_blur), v.shadow.as_ref().map(|s| s.blur), v.inner_shadow.as_ref().map(|s| s.blur)].into_iter().flatten().any(|x| !(0.0..=1000.0).contains(&x)) {
        return bad("背景和阴影模糊要在 0–1000 像素之间".into());
    }
    if v.transform.scale_x <= 0.0 || v.transform.scale_y <= 0.0 {
        return bad("缩放要大于 0（镜像用 flip_h/flip_v）".into());
    }
    let cr = &v.crop;
    if [cr.left, cr.top, cr.right, cr.bottom].iter().any(|x| !(0.0..1.0).contains(x)) || cr.left + cr.right >= 1.0 || cr.top + cr.bottom >= 1.0 {
        return bad("裁剪每边是 0–1 的比例，左右（上下）加起来要小于 1".into());
    }
    for (name, x) in &v.legacy_filter {
        if !LEGACY_FILTERS.contains(&name.as_str()) {
            return bad(format!("旧版滤镜不认得「{name}」，只认 {}", LEGACY_FILTERS.join("、")));
        }
        if !x.is_finite() || (name != "hue-rotate" && *x < 0.0) {
            return bad(format!("旧版滤镜 {name} 的数 {x} 不行（除了 hue-rotate 都不能是负的）"));
        }
    }
    if let Some(style) = &c.caption_style {
        if !matches!(c.source, Source::Cue(_)) {
            return bad("只有字幕可以单独设置字幕样式".into());
        }
        check_caption(style).map_err(|e| e.context(format!("片段 {}：", c.id)))?;
    }
    if let Source::Text(t) = &c.source {
        check_text(&t.style).map_err(|e| e.context(format!("片段 {}：", c.id)))?;
        if t.max_width.is_some_and(|w| !(w > 0.0 && w <= 1.0)) {
            return bad("文字换行宽度要大于 0 且不超过 1".into());
        }
        for r in &t.runs {
            if r.from >= r.to {
                return bad(format!("单独改的那截字 from {} 要小于 to {}", r.from, r.to));
            }
            if r.weight.is_some_and(|w| !(100..=900).contains(&w)) || r.size.is_some_and(|s| !(s > 0.0 && s.is_finite())) {
                return bad("单独改的那截字：字重要在 100–900 之间，字号倍数要大于 0".into());
            }
        }
    }
    if c.keyframes.get(&Prop::Volume).is_some_and(|keys| keys.iter().any(|k| !k.value.is_finite() || k.value < 0.0)) {
        return bad("音量关键帧不能小于 0".into());
    }
    if !(0.0..=10.0).contains(&c.audio.volume) {
        return bad("音量要在 0–10 倍之间".into());
    }
    Ok(())
}

pub(crate) fn validate(p: &Project) -> Result<()> {
    crate::io::check_depth(p)?;
    let stages = p.timelines.iter().filter_map(|t| t.body.as_ref().map(|b| &b.stage));
    for stage in std::iter::once(&p.stage).chain(stages) {
        if stage.width == 0 || stage.height == 0 || !stage.fps.is_valid() {
            return Err(Error::invalid("画布宽高和帧率都要大于 0，帧率每秒最多 1000000 帧"));
        }
        if let Some(m) = &stage.motion_blur {
            m.check()?;
        }
    }
    if p.tracks.iter().filter(|t| t.main).count() > 1 {
        return Err(Error::invalid("只能有一条主轨"));
    }
    let mut seen = HashSet::new();
    for (ti, t) in p.tracks.iter().enumerate() {
        if let Some(style) = &t.caption_style {
            check_caption(style).map_err(|e| e.context(format!("轨道 {}：", t.id)))?;
        }
        if !seen.insert(&t.id) {
            return Err(Error::invalid(format!("id {} 重复了", t.id)));
        }
        if t.main && t.kind != TrackKind::Video {
            return Err(Error::invalid("主轨必须是视频轨"));
        }
        for c in &t.clips {
            if !seen.insert(&c.id) {
                return Err(Error::invalid(format!("id {} 重复了", c.id)));
            }
            check_clip(c, t.kind)?;
        }
        for w in t.clips.windows(2) {
            if w[0].end() > w[1].start {
                return Err(Error::overlap(format!("「{}」上片段 {}（{}）和 {}（{}）重叠了", t.display_name(ti), w[0].id, span(&w[0]), w[1].id, span(&w[1]))));
            }
        }
    }
    crate::timelines::validate(p)
}


fn right_copy(p: &mut Project, mut right: Clip, created: &mut Vec<Id>, copies: &mut HashMap<Id, Id>) -> Result<Clip> {
    let id = take_id(p, None, "c", created)?;
    copies.insert(right.id, id.clone());
    right.id = id;
    if right.timeline.is_none() {
        copies.extend(reid_inside(p, &mut right.source)?);
    }
    Ok(right)
}

fn split_clip(c: &mut Clip, at: Us, new_id: Id, copies: &mut HashMap<Id, Id>) -> Result<Clip> {
    let old_start = c.start;
    let old_end = c.end();
    let old_len = old_end - old_start;
    let old_src = c.src_len();
    if !(at > old_start && at < old_end) {
        return Err(Error::invalid(format!("切点 {} 不在片段 {}（{}）中间", fmt_time(at), c.id, span(c))));
    }
    if old_src < 2 || old_len < 2 {
        return Err(Error::invalid(format!("片段 {} 太短了，切不开", c.id)));
    }
    let is_curve = c.takes_speed() && matches!(c.speed, Speed::Curve(_));
    let want_left = at - old_start;
    let (off, right_off, left_len) = if is_curve {
        let Some((off, left_len)) = c.plan_curve_split(want_left) else {
            return Err(Error::invalid(format!("片段 {} 的曲线变速在 {} 处切不开", c.id, fmt_time(at))));
        };
        (off, off, left_len)
    } else {
        c.plan_constant_split(want_left).unwrap_or_else(|| {
            let off = c.view_offset(want_left).clamp(1, old_src - 1);
            (off, off, want_left)
        })
    };
    let mut right = c.clone();
    c.keep_view_for(0, off, Some(left_len));
    let right_start = c.end();
    right.keep_view_for(right_off, old_src, Some(old_len - left_len));
    copies.insert(right.id, new_id.clone());
    right.id = new_id;
    right.start = right_start;
    if c.len() != left_len || right.end() != old_end {
        return Err(Error::invalid(format!("片段 {} 在 {} 处无法保持总时长切开", c.id, fmt_time(at))));
    }
    right.transition = None;
    c.audio.fade_out = 0;
    right.audio.fade_in = 0;
    c.visual.anim.exit = None;
    right.visual.anim.enter = None;
    Ok(right)
}

fn trim_seam(c: &mut Clip, edge: Edge, at: Us, cover_after: Option<Us>) -> Result<()> {
    let (start, end) = (c.start, c.end());
    if !c.takes_speed() || !matches!(c.speed, Speed::Constant(s) if s < 1.0) {
        return trim_clip(c, edge, at - if edge == Edge::Start { start } else { end }, 1);
    }
    let n = c.src_len();
    let want = if edge == Edge::Start { end - at } else { at - start };
    if want <= 0 {
        return Err(Error::invalid(format!("片段 {} 裁完不到一帧了", c.id)));
    }
    if let Some(limit) = cover_after {
        let keep = c.constant_src_for(want, true).min(n);
        if end - crate::speed::timeline_len(&c.speed, keep) > limit {
            return trim_clip(c, Edge::Start, at - start, 1);
        }
    }
    let keep = c.view_offset(want).max(1 + (want - 1) / 10).min(n);
    if edge == Edge::Start {
        c.keep_view_for(n - keep, n, Some(want));
        c.start = at;
    } else {
        c.keep_view_for(0, keep, Some(want));
    }
    if c.len() != want {
        return Err(Error::invalid(format!("片段 {} 无法对齐剪点", c.id)));
    }
    Ok(())
}

fn carve_clip(c: &mut Clip, a: Us, b: Us, mut right: Clip, overwrite: bool) -> Result<Clip> {
    trim_seam(c, Edge::End, a, None)?;
    trim_seam(&mut right, Edge::Start, b, overwrite.then_some(a))?;
    right.transition = None;
    right.link = None;
    c.audio.fade_out = 0;
    right.audio.fade_in = 0;
    c.visual.anim.exit = None;
    right.visual.anim.enter = None;
    Ok(right)
}

fn extend(c: &mut Clip, head: bool, d: Us) -> Result<()> {
    let want_len = c.len().checked_add(d).ok_or_else(time_overflow)?;
    let low = head != c.reverse;
    let room = if !c.takes_speed() {
        Us::MAX
    } else if low {
        c.src_in.max(0)
    } else {
        c.source.duration().map_or(Us::MAX, |dur| dur.saturating_sub(c.src_out).max(0))
    };
    let not_enough = |c: &Clip| {
        let side = if head { "前面" } else { "后面" };
        let old_len = c.len().max(0);
        let old_src = c.src_len().max(1);
        let avail_room = room.max(0);
        let by_rate = ((old_len as i128) * (avail_room as i128) / (old_src as i128))
            .min(Us::MAX as i128) as Us;
        let max_more = if c.takes_speed() && matches!(c.speed, Speed::Curve(_)) && avail_room < Us::MAX {
            let by_bound = curve_len_bounds(old_src.saturating_add(avail_room))
                .1
                .saturating_sub(old_len);
            by_rate.min(by_bound)
        } else {
            by_rate
        };
        Error::invalid(format!("片段 {} {}的素材不够了，最多还能拉 {}", c.id, side, fmt_time(max_more.max(0))))
    };
    if c.takes_speed() && matches!(c.speed, Speed::Curve(_)) {
        if let Speed::Curve(pts) = &c.speed {
            if !curve_points_valid(pts) {
                return Err(Error::invalid(format!("片段 {} 的曲线变速不合法", c.id)));
            }
        }
        let old_src = c.src_len();
        let old_len = c.len();
        let ideal_d_src = (d as f64 * old_src as f64 / old_len.max(1) as f64).round() as Us;
        let (s_lo, s_hi) = curve_src_bounds(want_len);
        let max_src = old_src.saturating_add(room);
        let lo = old_src.max(s_lo);
        let hi = max_src.min(s_hi);
        if ideal_d_src > room || s_lo > max_src {
            return Err(not_enough(c));
        }
        if lo > hi {
            return Err(Error::invalid(format!("片段 {} 的曲线变速超出合法范围", c.id)));
        }
        let d_src = old_src.saturating_add(ideal_d_src).clamp(lo, hi) - old_src;
        if low {
            c.src_in = c.src_in.checked_sub(d_src).ok_or_else(time_overflow)?;
        } else {
            c.src_out = c.src_out.checked_add(d_src).ok_or_else(time_overflow)?;
        }
        c.fit_curve_to(want_len);
        if c.len() != want_len {
            return Err(Error::invalid(format!("片段 {} 拉长后曲线时长未能对齐", c.id)));
        }
        return Ok(());
    }
    let d_src = (c.constant_src_for(want_len, false) - c.src_len()).max(0);
    if d_src > room {
        return Err(not_enough(c));
    }
    if low {
        c.src_in = c.src_in.checked_sub(d_src).ok_or_else(time_overflow)?
    } else {
        c.src_out = c.src_out.checked_add(d_src).ok_or_else(time_overflow)?
    }
    Ok(())
}

fn trim_clip(c: &mut Clip, edge: Edge, delta: Us, min_len: Us) -> Result<()> {
    let len = c.len();
    let short = match edge {
        Edge::Start => delta,
        Edge::End => delta.checked_neg().ok_or_else(time_overflow)?,
    };
    if short > 0 && len.saturating_sub(short) < min_len {
        return Err(Error::invalid(format!("片段 {} 裁完不到一帧了", c.id)));
    }
    let is_curve = c.takes_speed() && matches!(c.speed, Speed::Curve(_));
    match edge {
        Edge::Start if delta > 0 => {
            let want_len = len - delta;
            if is_curve {
                let Some((a, b)) = c.plan_curve_trim(true, want_len) else {
                    return Err(Error::invalid(format!("片段 {} 的曲线变速无法裁头到目标位置", c.id)));
                };
                c.keep_view_for(a, b, Some(want_len));
                if c.len() != want_len {
                    return Err(Error::invalid(format!("片段 {} 裁头后曲线时长未能对齐", c.id)));
                }
            } else {
                let n = c.src_len();
                let keep = c.constant_src_for(want_len, true).min(n);
                c.keep_view_for(n - keep, n, None);
            }
        }
        Edge::Start => {
            if c.start.checked_add(delta).ok_or_else(time_overflow)? < 0 {
                return Err(Error::invalid(format!("片段 {} 的片头不能拉到 0 秒之前", c.id)));
            }
            extend(c, true, delta.checked_neg().ok_or_else(time_overflow)?)?;
        }
        Edge::End if delta < 0 => {
            let want_len = len + delta;
            if is_curve {
                let Some((a, b)) = c.plan_curve_trim(false, want_len) else {
                    return Err(Error::invalid(format!("片段 {} 的曲线变速无法裁尾到目标位置", c.id)));
                };
                c.keep_view_for(a, b, Some(want_len));
                if c.len() != want_len {
                    return Err(Error::invalid(format!("片段 {} 裁尾后曲线时长未能对齐", c.id)));
                }
            } else {
                let keep = c.constant_src_for(want_len, false).min(c.src_len());
                c.keep_view_for(0, keep, None);
            }
        }
        Edge::End => extend(c, false, delta)?,
    }
    if edge == Edge::Start {
        c.start = c.start.checked_add(len).and_then(|end| end.checked_sub(c.len())).ok_or_else(time_overflow)?;
    }
    Ok(())
}

fn new_cue(id: Id, cue: &CueInput) -> Result<Clip> {
    if cue.start < 0 || cue.end <= cue.start {
        return Err(Error::invalid(format!("字幕「{}」的结束要晚于开始", cue.text)));
    }
    let words = cue.words.iter().map(|w| Ok(WordTime {
        text: w.text.clone(),
        start: w.start.checked_sub(cue.start).ok_or_else(time_overflow)?,
        end: w.end.checked_sub(cue.start).ok_or_else(time_overflow)?,
    })).collect::<Result<_>>()?;
    Ok(Clip::new(id, Source::Cue(CueContent { text: cue.text.clone(), words, second: cue.second.clone() }), cue.start, 0, cue.end - cue.start))
}

fn visual_clip<'a>(p: &'a mut Project, id: &Id) -> Result<&'a mut Clip> {
    let (t, _) = locate(p, id)?;
    if !p.tracks[t].kind.is_visual() {
        return Err(Error::invalid(format!("片段 {id} 是声音，没有画面")));
    }
    clip_mut(p, id)
}

pub(crate) fn copy_duck(p: &mut Project, copies: &HashMap<Id, Id>) {
    if copies.is_empty() {
        return;
    }
    let Some(raw) = p.meta.get_mut("duck") else { return };
    let Ok(mut book) = serde_json::from_str::<Value>(raw) else { return };
    let Some(records) = book.get_mut("recs").and_then(Value::as_array_mut) else { return };
    let extra: Vec<_> = records.iter().filter_map(|r| {
        let new = copies.get(&Id::from(r["clip"].as_str()?))?;
        let mut copy = r.clone();
        copy["clip"] = json!(new);
        Some(copy)
    }).collect();
    if !extra.is_empty() {
        records.extend(extra);
        *raw = book.to_string();
    }
}

pub(crate) fn follow_beats(before: &Project, after: &mut Project, created: &[Id]) {
    if before.markers.is_empty() || before.active_timeline() != after.active_timeline() {
        return;
    }
    let Some(book) = before.meta.get("beats").and_then(|s| serde_json::from_str::<Value>(s).ok()) else { return };
    let Some(records) = book["marks"].as_array() else { return };
    let old: HashMap<_, _> = before.markers.iter().map(|m| (&m.id, m.at)).collect();
    let records: HashMap<_, _> = records.iter().filter_map(|r| Some((r["id"].as_str()?, (r["src"].as_str()?, r["at"].as_i64()?)))).collect();
    let mut changed = false;
    after.markers.retain_mut(|m| {
        let Some(&(src, moment)) = records.get(m.id.as_str()) else { return true };
        let Some(&at) = old.get(&m.id) else { return true };
        let Some(owner) = before.tracks.iter().flat_map(|t| &t.clips)
            .filter(|c| c.source.path() == Some(src) && c.time_of_moment(moment).is_some_and(|t| t.abs_diff(at) <= TOUCH as u64))
            .min_by_key(|c| (c.end() == at, !m.id.as_str().starts_with(&format!("beat-{}-", c.id)))) else { return true };
        let matches = |c: &&Clip| c.source.path() == Some(src) && c.time_of_moment(moment).is_some();
        let clips = || after.tracks.iter().flat_map(|t| &t.clips);
        let dest = clips().find(|c| c.id == owner.id && matches(c))
            .or_else(|| clips().find(|c| created.contains(&c.id) && matches(c) && c.src_in >= owner.src_in && c.src_out <= owner.src_out));
        let Some(dest) = dest else { return false };
        if let Some(next) = dest.time_of_moment(moment) {
            changed |= next != m.at;
            m.at = next;
        }
        true
    });
    if changed {
        after.markers.sort_by_key(|m| m.at);
    }
}


pub(crate) fn apply_one(p: &mut Project, op: &Op, created: &mut Vec<Id>) -> Result<()> {
    let none = Ids::new();
    let no_split = HashMap::new();
    let mut copies = HashMap::new();
    let frame = p.stage.fps.frame_us();
    match op {
        Op::Patch(patch) => patch.apply_to(p),
        Op::AddTimeline { .. }
        | Op::DuplicateTimeline { .. }
        | Op::RenameTimeline { .. }
        | Op::RemoveTimeline { .. }
        | Op::SwitchTimeline { .. }
        | Op::MoveTimeline { .. }
        | Op::OpenCompound { .. }
        | Op::NestTimeline { .. } => crate::timelines::apply_op(p, op, created)?,

        Op::AddTrack { kind, at, name, id } => {
            let id = take_id(p, id.as_ref(), "t", created)?;
            let mut t = Track::new(id, *kind);
            t.name = name.clone();
            if let Some(cs) = &mut t.caption_style {
                cs.transform.y = p.stage.height as f64 * 0.3;
            }
            let at = at.unwrap_or(p.tracks.len()).min(p.tracks.len());
            p.tracks.insert(at, t);
        }
        Op::RemoveTrack { track } => {
            let ti = tidx(p, track)?;
            unlocked(p, ti)?;
            if p.tracks[ti].main {
                return Err(Error::invalid("主轨不能删"));
            }
            p.tracks.remove(ti);
        }
        Op::MoveTrack { track, to } => {
            let ti = tidx(p, track)?;
            let t = p.tracks.remove(ti);
            let to = (*to).min(p.tracks.len());
            p.tracks.insert(to, t);
        }
        Op::SetTrack { track, path, value } => {
            let ti = tidx(p, track)?;
            if path != "/locked" {
                unlocked(p, ti)?;
            }
            if TRACK_FIXED.iter().any(|x| path == x || path.starts_with(&format!("{x}/"))) {
                return Err(Error::invalid(format!("{path} 不能直接改")));
            }
            let was_main = main_index(p);
            set_json(&mut p.tracks[ti], path, value, "轨道")?;
            if path == "/height" && p.tracks[ti].height.is_some_and(|h| !(20..=160).contains(&h)) {
                return Err(Error::invalid("轨道高度应在 20 到 160 像素之间"));
            }
            if path == "/main" && p.tracks[ti].main {
                for (i, t) in p.tracks.iter_mut().enumerate() {
                    t.main = i == ti;
                }
                if was_main != Some(ti) {
                    pack_main(p, None);
                }
            }
        }

        Op::AddClip { track, clip } => {
            let ti = tidx(p, track)?;
            unlocked(p, ti)?;
            let mut c = clip.clone();
            c.id = take_id(p, Some(&c.id), "c", created)?;
            check_clip(&c, p.tracks[ti].kind)?;
            if magnet_on(p, ti) {
                let rides = rides_of(p, &none);
                let (id, at) = (c.id.clone(), c.start);
                let first = created.len() - 1;
                p.tracks[ti].clips.push(c);
                pack_main(p, Some((&id, at)));
                carry(p, rides, &none, &no_split, created)?;
                created[first..].rotate_left(1);
            } else {
                ensure_fits(p, ti, c.start, c.end(), &none)?;
                p.tracks[ti].clips.push(c);
            }
        }
        Op::OverwriteClip { track, at, clip } => {
            let ti = tidx(p, track)?;
            unlocked(p, ti)?;
            let mut c = clip.clone();
            c.start = *at;
            if magnet_on(p, ti) {
                c.start = c.start.min(p.tracks[ti].clips.last().map_or(0, Clip::end));
            }
            check_clip(&c, p.tracks[ti].kind)?;
            c.id = take_id(p, Some(&c.id), "c", created)?;
            let (a, b) = (c.start, c.end());
            p.tracks[ti].clips.push(c);
            let mut tail = p.tracks[ti].clips.iter().find(|old| old.start < a && old.end() > b).cloned()
                .map(|c| right_copy(p, c, created, &mut copies)).transpose()?;
            let mut clips = std::mem::take(&mut p.tracks[ti].clips);
            let out = &mut p.tracks[ti].clips;
            out.push(clips.pop().expect("刚放入的新片段"));
            for mut old in clips {
                let (s, e) = (old.start, old.end());
                if e <= a || s >= b {
                    out.push(old);
                } else if s < a && e > b {
                    let right = carve_clip(&mut old, a, b, tail.take().expect("跨过覆盖区的片段有右半边"), true)?;
                    out.extend([old, right]);
                } else if s < a {
                    trim_seam(&mut old, Edge::End, a, None)?;
                    out.push(old);
                } else if e > b {
                    trim_seam(&mut old, Edge::Start, b, Some(a))?;
                    out.push(old);
                }
            }
            yield_overlaps(&mut p.tracks[ti])?;
        }
        Op::InsertClip { track, at, clip } => {
            let ti = tidx(p, track)?;
            unlocked(p, ti)?;
            let mut c = clip.clone();
            c.id = take_id(p, Some(&c.id), "c", created)?;
            c.start = (*at).max(0);
            check_clip(&c, p.tracks[ti].kind)?;
            let mut skip = Ids::new();
            skip_tracks(p, &mut skip, [ti]);
            let rides = rides_of(p, &skip);
            let mut split = HashMap::new();
            if let Some(ci) = p.tracks[ti].clips.iter().position(|x| x.start < c.start && x.end() > c.start) {
                let rid = fresh_id(p, "c")?;
                let mut right = split_clip(&mut p.tracks[ti].clips[ci], c.start, rid.clone(), &mut copies)?;
                if right.timeline.is_none() {
                    copies.extend(reid_inside(p, &mut right.source)?);
                }
                c.start = right.start;
                right.link = None;
                split.insert(p.tracks[ti].clips[ci].id.clone(), rid.clone());
                created.push(rid);
                p.tracks[ti].clips.push(right);
            }
            ripple(&mut p.tracks[ti], c.start, c.len(), &none)?;
            let (id, at) = (c.id.clone(), c.start);
            p.tracks[ti].clips.push(c);
            pack_main(p, Some((&id, at)));
            carry(p, rides, &none, &split, created)?;
        }

        Op::Split { clip: id, at } => {
            let (ti, _) = locate(p, id)?;
            unlocked(p, ti)?;
            let c = clip(p, id)?;
            if !(*at > c.start && *at < c.end()) {
                return Err(Error::invalid(format!("切点 {} 不在片段 {}（{}）中间", fmt_time(*at), id, span(c))));
            }
            if c.src_len() < 2 {
                return Err(Error::invalid(format!("片段 {} 太短了，切不开", id)));
            }
            let mut rights = Vec::new();
            for m in group(p, id)? {
                let (ti, ci) = locate(p, &m)?;
                let c = &p.tracks[ti].clips[ci];
                if p.tracks[ti].locked || c.src_len() < 2 || !(*at > c.start && *at < c.end()) {
                    continue;
                }
                let rid = fresh_id(p, "c")?;
                let mut right = split_clip(&mut p.tracks[ti].clips[ci], *at, rid.clone(), &mut copies)?;
                if right.timeline.is_none() {
                    copies.extend(reid_inside(p, &mut right.source)?);
                }
                created.push(rid);
                rights.push((ti, right));
            }
            let link = (rights.len() > 1).then(|| take_id(p, None, "g", created)).transpose()?;
            for (ti, mut r) in rights {
                r.link = link.clone();
                p.tracks[ti].clips.push(r);
            }
        }

        Op::Delete { clips, ripple: rip } => {
            let mut ids = Vec::new();
            let mut captions_only = !*rip && !clips.is_empty();
            for id in clips {
                for m in group(p, id)? {
                    let (ti, _) = locate(p, &m)?;
                    captions_only &= p.tracks[ti].kind == TrackKind::Caption;
                    if p.tracks[ti].locked {
                        return Err(Error::locked(format!("片段 {m} 在锁着的轨道「{}」上，删不了", tname(p, ti))));
                    }
                    if !ids.contains(&m) {
                        ids.push(m);
                    }
                }
            }
            let set: Ids = ids.iter().cloned().collect();
            let mut skip = set.clone();
            if *rip {
                let tis: Vec<usize> = ids.iter().filter_map(|i| locate(p, i).ok()).map(|l| l.0).collect();
                skip_tracks(p, &mut skip, tis);
            }
            let rides = if captions_only { Vec::new() } else { rides_of(p, &skip) };
            let mut spans: Vec<(usize, Us, Us)> = Vec::new();
            for id in &ids {
                let (ti, ci) = locate(p, id)?;
                let c = p.tracks[ti].clips.remove(ci);
                spans.push((ti, c.start, c.end()));
            }
            if *rip {
                spans.sort_by_key(|s| std::cmp::Reverse(s.1));
                for (ti, s, e) in spans {
                    if magnet_on(p, ti) {
                        continue;
                    }
                    let t = &mut p.tracks[ti];
                    let e = t.clips.iter().map(|c| c.start).filter(|&x| x > s).fold(e, Us::min);
                    ripple(t, e, s - e, &none)?;
                }
            }
            if !captions_only {
                pack_main(p, None);
                carry(p, rides, &set, &no_split, created)?;
            }
        }

        Op::Trim { clip: id, edge, to, ripple: rip } => {
            let (lt, lc) = locate(p, id)?;
            unlocked(p, lt)?;
            let lead = &p.tracks[lt].clips[lc];
            let delta = match edge {
                Edge::Start => to.checked_sub(lead.start),
                Edge::End => to.checked_sub(lead.end()),
            }.ok_or_else(time_overflow)?;
            if delta == 0 {
                return Ok(());
            }
            let members = group(p, id)?;
            let mut skip: Ids = members.iter().cloned().collect();
            if *rip {
                let tis: Vec<usize> = members.iter().filter_map(|i| locate(p, i).ok()).map(|l| l.0).collect();
                skip_tracks(p, &mut skip, tis);
            }
            let rides = rides_of(p, &skip);
            for m in &members {
                let (ti, ci) = locate(p, m)?;
                if p.tracks[ti].locked {
                    continue;
                }
                let c = &mut p.tracks[ti].clips[ci];
                let (old_start, old_end) = (c.start, c.end());
                trim_clip(c, *edge, delta, frame)?;
                let shift = c.len() - (old_end - old_start);
                let skip: Ids = [m.clone()].into();
                if *rip || magnet_on(p, ti) {
                    let t = &mut p.tracks[ti];
                    t.clips[ci].start = old_start;
                    ripple(t, old_end, shift, &skip)?;
                } else {
                    let c = &p.tracks[ti].clips[ci];
                    ensure_fits(p, ti, c.start, c.end(), &skip)?;
                }
            }
            pack_main(p, None);
            carry(p, rides, &none, &no_split, created)?;
        }

        Op::Slip { clip: id, by } => {
            let file = |c: &Clip| match &c.source {
                Source::Video { path, .. } | Source::Audio { path, .. } => Some(path.clone()),
                _ => None,
            };
            let lead = file(clip(p, id)?);
            for m in group(p, id)? {
                if &m != id && file(clip(p, &m)?) != lead {
                    continue;
                }
                let (ti, ci) = locate(p, &m)?;
                if p.tracks[ti].locked {
                    if &m == id {
                        unlocked(p, ti)?;
                    }
                    continue;
                }
                let c = &mut p.tracks[ti].clips[ci];
                let dur = match &c.source {
                    Source::Video { duration, .. } | Source::Audio { duration, .. } => *duration,
                    _ if &m == id => return Err(Error::invalid(format!("片段 {m} 不是视频或音频，没有别的段可选"))),
                    _ => continue,
                };
                let a = c.src_in.checked_add(*by).ok_or_else(time_overflow)?;
                let b = c.src_out.checked_add(*by).ok_or_else(time_overflow)?;
                if a < 0 || dur.is_some_and(|d| b > d) {
                    return Err(Error::invalid(format!("片段 {m} 往{}挪 {} 就出了素材（素材 {}）", if *by < 0 { "前" } else { "后" }, fmt_time(by.saturating_abs()), dur.map_or("长度不知道".into(), fmt_time))));
                }
                (c.src_in, c.src_out) = (a, b);
                for (prop, keys) in c.keyframes.iter_mut() {
                    if *prop != Prop::Volume {
                        for k in keys {
                            k.at = k.at.checked_add(*by).ok_or_else(time_overflow)?;
                        }
                    }
                }
            }
        }

        Op::Move { clip: id, start, track } => {
            let (lt, lc) = locate(p, id)?;
            unlocked(p, lt)?;
            let dest = match track {
                Some(t) => tidx(p, t)?,
                None => lt,
            };
            unlocked(p, dest)?;
            let lead = &p.tracks[lt].clips[lc];
            if !p.tracks[dest].kind.accepts(&lead.source) {
                return Err(Error::invalid(format!("{}轨上不能放{}", p.tracks[dest].kind.label(), lead.source.label())));
            }
            if *start < 0 {
                return Err(Error::invalid("不能挪到 0 秒之前"));
            }
            let delta = start.checked_sub(lead.start).ok_or_else(time_overflow)?;
            let members = group(p, id)?;
            let set: Ids = members.iter().cloned().collect();
            let rides = rides_of(p, &set);
            let mut taken = Vec::new();
            for m in &members {
                let (ti, ci) = locate(p, m)?;
                if p.tracks[ti].locked {
                    continue;
                }
                let mut c = p.tracks[ti].clips.remove(ci);
                c.start = c.start.checked_add(delta).ok_or_else(time_overflow)?;
                if c.start < 0 {
                    return Err(Error::invalid(format!("跟它编组的片段 {m} 会被挪到 0 秒之前")));
                }
                taken.push((if m == id { dest } else { ti }, c));
            }
            for (ti, c) in taken {
                if !magnet_on(p, ti) {
                    ensure_fits(p, ti, c.start, c.end(), &none)?;
                }
                p.tracks[ti].clips.push(c);
            }
            pack_main(p, Some((id, *start)));
            carry(p, rides, &none, &no_split, created)?;
        }

        Op::SetSpeed { clip: id, speed, ripple: rip } => {
            let speed = match speed {
                Speed::Constant(s) if !(SPEED_MIN..=SPEED_MAX).contains(s) => return Err(Error::invalid(format!("倍速 {s} 不行，要在 0.1–100 之间"))),
                Speed::Constant(s) => Speed::Constant(*s),
                Speed::Curve(pts) => Speed::Curve(normalize_curve(pts)?),
            };
            let c = clip(p, id)?;
            if !c.takes_speed() {
                return Err(Error::invalid(format!("{}没有倍速，改时长请用裁剪（trim）", c.source.label())));
            }
            let (lt, _) = locate(p, id)?;
            unlocked(p, lt)?;
            let members: Vec<Id> = group(p, id)?.into_iter().filter(|m| clip(p, m).is_ok_and(|c| c.takes_speed())).collect();
            let mut skip: Ids = members.iter().cloned().collect();
            if *rip {
                let tis: Vec<usize> = members.iter().filter_map(|i| locate(p, i).ok()).map(|l| l.0).collect();
                skip_tracks(p, &mut skip, tis);
            }
            let rides = rides_of(p, &skip);
            for m in &members {
                let (ti, ci) = locate(p, m)?;
                if p.tracks[ti].locked {
                    continue;
                }
                let c = &mut p.tracks[ti].clips[ci];
                let old_end = c.end();
                c.speed = speed.clone();
                let c = c.clone();
                let delta = c.end() - old_end;
                let skip: Ids = [m.clone()].into();
                if *rip || magnet_on(p, ti) {
                    ripple(&mut p.tracks[ti], old_end, delta, &skip)?;
                } else if let Some(b) = blocker(&p.tracks[ti], c.start, c.end(), &skip) {
                    let room = b.start - c.start;
                    return Err(Error::overlap(format!(
                        "变慢以后会压到后面的片段 {}；不推后面的话最慢 {:.2} 倍，或者用 ripple 让后面的往后让",
                        b.id,
                        (c.src_len() as f64 / room.max(1) as f64 * 100.0).ceil() / 100.0
                    )));
                }
            }
            pack_main(p, None);
            carry(p, rides, &none, &no_split, created)?;
        }

        Op::CutRange { start, end } => {
            let (a, b) = (*start, *end);
            if a < 0 || b <= a {
                return Err(Error::invalid(format!("要拿掉的一段 {}–{} 不对", fmt_time(a), fmt_time(b))));
            }
            let d = b - a;
            let straddle: Vec<Clip> = p.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).filter(|c| c.start < a && c.end() > b).cloned().collect();
            let mut rights = HashMap::new();
            for c in straddle {
                rights.insert(c.id.clone(), right_copy(p, c, created, &mut copies)?);
            }
            for t in p.tracks.iter_mut().filter(|t| !t.locked) {
                let mut out = Vec::new();
                for mut c in std::mem::take(&mut t.clips) {
                    let (s, e) = (c.start, c.end());
                    if e <= a {
                        out.push(c);
                    } else if s >= b {
                        c.start -= d;
                        out.push(c);
                    } else if s >= a && e <= b {
                    } else if let Some(right) = rights.remove(&c.id) {
                        let mut right = carve_clip(&mut c, a, b, right, false)?;
                        right.start -= d;
                        out.extend([c, right]);
                    } else if s < a {
                        trim_seam(&mut c, Edge::End, a, None)?;
                        out.push(c);
                    } else {
                        trim_seam(&mut c, Edge::Start, b, None)?;
                        c.start -= d;
                        out.push(c);
                    }
                }
                t.clips = out;
                yield_overlaps(t)?;
            }
            for m in &mut p.markers {
                m.at = if m.at >= b { m.at - d } else { m.at.min(a) };
            }
        }
        Op::Set { clip: id, path, value } => {
            if CLIP_FIXED.iter().any(|x| path == x || path.starts_with(&format!("{x}/"))) {
                return Err(Error::invalid(format!("{path} 不能直接改：时间用 trim/move，倍速用 set_speed，倒放用 reverse，编组用 link")));
            }
            set_json(clip_mut(p, id)?, path, value, "片段")?;
        }
        Op::SetKeyframe { clip: id, prop, at, value, ease } => {
            let c = clip_mut(p, id)?;
            if *at < c.start || *at > c.end() {
                return Err(Error::invalid(format!("{} 不在片段 {}（{}）上", fmt_time(*at), id, span(c))));
            }
            if prop.slot(c).is_none() {
                return Err(Error::invalid(format!("片段 {id} 还没有蒙版，先加蒙版再打蒙版关键帧")));
            }
            let m = c.moment_at(*at);
            let tol = (frame / 2).max(1) as u64;
            let mut keys = c.keyframes.remove(prop).unwrap_or_default();
            keys.retain(|k| k.at != m && c.time_of_moment(k.at).is_none_or(|t| t.abs_diff(*at) >= tol));
            keys.push(Keyframe { at: m, value: *value, ease: *ease });
            c.keyframes.insert(*prop, keys);
        }
        Op::RemoveKeyframe { clip: id, prop, at } => {
            let c = clip_mut(p, id)?;
            let tol = (frame / 2).max(1) as u64;
            let i = c.keyframes.get(prop).and_then(|keys| keys.iter().position(|k| {
                c.time_of_moment(k.at).is_some_and(|t| t.abs_diff(*at) < tol)
            })).ok_or_else(|| {
                Error::not_found(format!("片段 {id} 在 {} 没有 {prop:?} 关键帧（片段从 {} 开始）", fmt_time(*at), fmt_time(c.start)))
            })?;
            if let Some(k) = c.keyframes.get_mut(prop) {
                k.remove(i);
            }
        }
        Op::AddTransition { clip: id, kind, duration } => {
            let (ti, ci) = locate(p, id)?;
            unlocked(p, ti)?;
            let t = &p.tracks[ti];
            if t.kind != TrackKind::Video {
                return Err(Error::invalid("转场只能加在视频轨上"));
            }
            let Some(prev) = ci.checked_sub(1).map(|i| &t.clips[i]).filter(|x| x.end() == t.clips[ci].start) else {
                return Err(Error::invalid(format!("片段 {id} 前面没有紧挨着的片段，转场要加在两个片段的接缝上")));
            };
            let max = prev.len().min(t.clips[ci].len());
            if *duration <= 0 || *duration > max {
                return Err(Error::invalid(format!("转场时长要在 0–{} 之间", fmt_time(max))));
            }
            p.tracks[ti].clips[ci].transition = Some(Transition { kind: kind.clone(), duration: *duration });
        }
        Op::RemoveTransition { clip: id } => clip_mut(p, id)?.transition = None,
        Op::Freeze { clip: id, at, duration, id: fid } => {
            let (ti, ci) = locate(p, id)?;
            unlocked(p, ti)?;
            let c = &p.tracks[ti].clips[ci];
            let Source::Video { path, .. } = &c.source else {
                return Err(Error::invalid("只有视频能定格"));
            };
            if !(*at > c.start && *at < c.end()) {
                return Err(Error::invalid(format!("定格点 {} 不在片段 {}（{}）中间", fmt_time(*at), id, span(c))));
            }
            if c.src_len() < 2 {
                return Err(Error::invalid(format!("片段 {} 太短了，定格切不开", id)));
            }
            if *duration <= 0 {
                return Err(Error::invalid("定格时长要大于 0"));
            }
            let path = path.clone();
            let visual = Visual { anim: Animations::default(), ..c.visual.clone() };
            let mut skip = Ids::new();
            skip_tracks(p, &mut skip, [ti]);
            let rides = rides_of(p, &skip);
            let rid = fresh_id(p, "c")?;
            let mut right = split_clip(&mut p.tracks[ti].clips[ci], *at, rid.clone(), &mut copies)?;
            let cut_at = right.start;
            let m = right.moment_at(cut_at);
            let mut fz = Clip::new(Id::default(), Source::Freeze { path, at: m }, cut_at, 0, *duration);
            fz.face_mask = right.face_mask.as_ref().map(|f| f.still_at(m, right.source.duration()));
            fz.name = "定格".into();
            fz.visual = visual;
            right.link = None;
            created.push(rid.clone());
            fz.id = take_id(p, fid.as_ref(), "c", created)?;
            let t = &mut p.tracks[ti];
            t.clips.push(right);
            ripple(t, cut_at, *duration, &none)?;
            let fid = fz.id.clone();
            t.clips.push(fz);
            pack_main(p, Some((&fid, cut_at)));
            carry(p, rides, &none, &[(id.clone(), rid)].into(), created)?;
        }
        Op::Reverse { clip: id } => {
            let c = clip_mut(p, id)?;
            if !c.takes_speed() {
                return Err(Error::invalid(format!("{}不能倒放", c.source.label())));
            }
            c.reverse = !c.reverse;
        }
        Op::Mirror { clip: id, vertical } => {
            let t = &mut visual_clip(p, id)?.visual.transform;
            if *vertical {
                t.flip_v = !t.flip_v
            } else {
                t.flip_h = !t.flip_h
            }
        }
        Op::Rotate { clip: id, degrees } => {
            let t = &mut visual_clip(p, id)?.visual.transform;
            let r = (t.rotation + degrees).rem_euclid(360.0);
            t.rotation = if r > 180.0 { r - 360.0 } else { r };
        }
        Op::Crop { clip: id, crop } => visual_clip(p, id)?.visual.crop = crop.clone(),
        Op::ReplaceSource { clip: id, source } => {
            let (ti, _) = locate(p, id)?;
            if !p.tracks[ti].kind.accepts(source) {
                return Err(Error::invalid(format!("{}轨上不能放{}", p.tracks[ti].kind.label(), source.label())));
            }
            let c = clip_mut(p, id)?;
            if c.face_mask.is_some() && !matches!(source, Source::Video { .. } | Source::Freeze { .. }) {
                return Err(Error::invalid(format!("片段 {id} 打过码，{0}还不能重新打码，换成{0}就挡不住了：要换{0}，先去掉这段的打码；不然换成视频", source.label())));
            }
            let len = c.len();
            let old_in = c.src_in;
            let old_src = c.src_len();
            let old_speed = (source.is_still() && c.takes_speed() && !c.speed.is_normal()).then(|| c.speed.clone());
            if source.is_still() || c.source.is_still() {
                c.speed = Speed::default();
            }
            if source.is_still() {
                (c.src_in, c.src_out) = (0, len);
            } else {
                if c.source.is_still() || c.src_in < 0 {
                    (c.src_in, c.src_out) = (0, c.src_len());
                }
                if let Some(d) = source.duration() {
                    if c.src_len() > d {
                        return Err(Error::invalid(format!("新素材只有 {}，片段要用 {}，不够长", fmt_time(d), fmt_time(c.src_len()))));
                    }
                    if c.src_out > d {
                        (c.src_in, c.src_out) = (0, c.src_len());
                    }
                }
            }
            if old_in != c.src_in || old_speed.is_some() {
                for (prop, keys) in &mut c.keyframes {
                    if *prop == Prop::Volume {
                        continue;
                    }
                    let mapped = |off: Us| -> Result<Us> {
                        match &old_speed {
                            Some(speed) if c.reverse => {
                                let view = old_src.checked_sub(off).ok_or_else(time_overflow)?;
                                len.checked_sub(crate::speed::local_of(speed, old_src, view)).ok_or_else(time_overflow)
                            }
                            Some(speed) => Ok(crate::speed::local_of(speed, old_src, off)),
                            None => Ok(off),
                        }
                    };
                    let inner = || keys.iter().filter_map(|k| k.at.checked_sub(old_in)).filter(|&off| off > 0 && off < old_src);
                    let head = inner().next().unwrap_or(old_src);
                    let tail = inner().next_back().unwrap_or(0);
                    for k in keys {
                        let off = k.at.checked_sub(old_in).ok_or_else(time_overflow)?;
                        let off = match old_speed {
                            Some(Speed::Curve(_)) if off < 0 => (off as f64 * mapped(head)? as f64 / head as f64).round() as Us,
                            Some(Speed::Curve(_)) if off > old_src => {
                                let extra = (off - old_src) as f64 * (len - mapped(tail)?) as f64 / (old_src - tail) as f64;
                                len.checked_add(extra.round() as Us).ok_or_else(time_overflow)?
                            }
                            _ => mapped(off)?,
                        };
                        k.at = c.src_in.checked_add(off).ok_or_else(time_overflow)?;
                    }
                }
            }
            c.source = source.clone();
            c.face_mask = c.face_mask.take().filter(|f| f.faces).map(|f| FaceMask { frames: Vec::new(), ok: false, leaks: Vec::new(), picks: Vec::new(), ..f });
            c.steady = None;
            c.matte.clear();
            c.face_points = None;
        }

        Op::AddCue { track, cue, id } => {
            let ti = tidx(p, track)?;
            unlocked(p, ti)?;
            let id = take_id(p, id.as_ref(), "c", created)?;
            let c = new_cue(id, cue)?;
            check_clip(&c, p.tracks[ti].kind)?;
            ensure_fits(p, ti, c.start, c.end(), &none)?;
            p.tracks[ti].clips.push(c);
        }
        Op::EditCue { clip: id, text, words, second } => {
            let c = clip_mut(p, id)?;
            let Source::Cue(cue) = &mut c.source else {
                return Err(Error::invalid(format!("片段 {id} 不是字幕")));
            };
            if let Some(t) = text {
                cue.text = t.clone();
            }
            if let Some(w) = words {
                cue.words = w.clone();
            }
            if let Some(s) = second {
                cue.second = (!s.is_empty()).then(|| s.clone());
            }
        }
        Op::SetCues { track, cues } => {
            let ti = tidx(p, track)?;
            unlocked(p, ti)?;
            if p.tracks[ti].kind != TrackKind::Caption {
                return Err(Error::invalid("只有字幕轨能放字幕"));
            }
            let mut sorted: Vec<&CueInput> = cues.iter().collect();
            sorted.sort_by_key(|c| c.start);
            for w in sorted.windows(2) {
                if w[0].end > w[1].start {
                    return Err(Error::overlap(format!("字幕「{}」和「{}」时间重叠了", w[0].text, w[1].text)));
                }
            }
            let mut out = Vec::new();
            for cue in sorted {
                let id = take_id(p, None, "c", created)?;
                out.push(new_cue(id, cue)?);
            }
            p.tracks[ti].clips = out;
        }

        Op::Link { clips } => {
            if clips.len() < 2 {
                return Err(Error::invalid("编组至少要两个片段"));
            }
            let mut link = None;
            for id in clips {
                let (ti, ci) = locate(p, id)?;
                unlocked(p, ti)?;
                link = link.or_else(|| p.tracks[ti].clips[ci].link.clone());
            }
            let link = match link {
                Some(l) => l,
                None => take_id(p, None, "g", created)?,
            };
            for id in clips {
                clip_mut(p, id)?.link = Some(link.clone());
            }
        }
        Op::Unlink { clips } => {
            for id in clips {
                clip_mut(p, id)?.link = None;
            }
            let mut count: HashMap<Id, usize> = HashMap::new();
            for c in p.tracks.iter().flat_map(|t| &t.clips) {
                if let Some(l) = &c.link {
                    *count.entry(l.clone()).or_default() += 1;
                }
            }
            for t in p.tracks.iter_mut().filter(|t| !t.locked) {
                for c in &mut t.clips {
                    if c.link.as_ref().is_some_and(|l| count[l] < 2) {
                        c.link = None;
                    }
                }
            }
        }
        Op::MakeCompound { clips, id: cid } => {
            if clips.is_empty() {
                return Err(Error::invalid("至少选一个片段"));
            }
            let mut locs = Vec::new();
            for id in clips {
                let (ti, _) = locate(p, id)?;
                unlocked(p, ti)?;
                locs.push((ti, id.clone()));
            }
            let home = locs.iter().map(|l| l.0).min().unwrap_or(0);
            if p.tracks[home].kind != TrackKind::Video {
                return Err(Error::invalid("复合片段要放在视频轨上：选中的片段里最下面那条轨得是视频轨"));
            }
            let set: Ids = clips.iter().cloned().collect();
            let rides = rides_of(p, &set);
            let s0 = clips.iter().filter_map(|i| clip(p, i).ok()).map(|c| c.start).min().unwrap_or(0);
            let e0 = clips.iter().filter_map(|i| clip(p, i).ok()).map(|c| c.end()).max().unwrap_or(0);
            let mut inner: Vec<Track> = Vec::new();
            let mut tis: Vec<usize> = locs.iter().map(|l| l.0).collect();
            tis.sort();
            tis.dedup();
            for ti in tis {
                let tid = fresh_id(p, "t")?;
                let mut t = Track::new(tid, p.tracks[ti].kind);
                t.caption_style = p.tracks[ti].caption_style.clone();
                let src = &mut p.tracks[ti].clips;
                let mut i = 0;
                while i < src.len() {
                    if set.contains(&src[i].id) {
                        let mut c = src.remove(i);
                        c.start -= s0;
                        c.link = None;
                        t.clips.push(c);
                    } else {
                        i += 1;
                    }
                }
                inner.push(t);
            }
            let id = take_id(p, cid.as_ref(), "c", created)?;
            let mut c = Clip::new(id.clone(), Source::Compound { tracks: inner }, s0, 0, e0 - s0);
            c.name = "复合片段".into();
            if !magnet_on(p, home) {
                ensure_fits(p, home, s0, e0, &none)?;
            }
            p.tracks[home].clips.push(c);
            pack_main(p, Some((&id, s0)));
            carry(p, rides, &none, &no_split, created)?;
        }
        Op::BreakCompound { clip: id } => {
            let (ti, ci) = locate(p, id)?;
            unlocked(p, ti)?;
            let c = &p.tracks[ti].clips[ci];
            let Source::Compound { tracks } = &c.source else {
                return Err(Error::invalid(format!("片段 {id} 不是复合片段")));
            };
            if !c.speed.is_normal() || c.reverse {
                return Err(Error::invalid("复合片段变过速或倒放过，先改回 1 倍正放再解开"));
            }
            let (win_s, win_e, offset) = (c.start, c.end(), c.start - c.src_in);
            let mut inner = tracks.clone();
            let referenced = c.timeline.is_some();
            if referenced {
                let mapping = crate::timelines::reid(p, &mut inner, &mut [], None)?;
                crate::edit::copy_duck(p, &mapping);
            }
            p.tracks[ti].clips.remove(ci);
            let mut home_used = false;
            for it in inner {
                let mut pieces = Vec::new();
                for mut x in it.clips {
                    x.start = x.start.checked_add(offset).ok_or_else(time_overflow)?;
                    if x.end() <= win_s || x.start >= win_e {
                        continue;
                    }
                    if x.start < win_s {
                        trim_seam(&mut x, Edge::Start, win_s, None)?;
                    }
                    if x.end() > win_e {
                        trim_seam(&mut x, Edge::End, win_e, None)?;
                    }
                    pieces.push(x);
                }
                let fits = |p: &Project, i: usize| pieces.iter().all(|x| blocker(&p.tracks[i], x.start, x.end(), &none).is_none());
                let dest = if !home_used && it.kind == TrackKind::Video && fits(p, ti) {
                    home_used = true;
                    Some(ti)
                } else {
                    (0..p.tracks.len()).find(|&i| p.tracks[i].kind == it.kind && !p.tracks[i].locked && !p.tracks[i].main && fits(p, i))
                };
                let dest = match dest {
                    Some(d) => d,
                    None => {
                        let tid = fresh_id(p, "t")?;
                        let mut t = Track::new(tid.clone(), it.kind);
                        t.caption_style = it.caption_style.clone();
                        created.push(tid);
                        p.tracks.insert(ti + 1, t);
                        ti + 1
                    }
                };
                if referenced {
                    for piece in &pieces {
                        created.push(piece.id.clone());
                        if let Some(group) = piece.link.as_ref().filter(|g| !created.contains(g)) {
                            created.push(group.clone());
                        }
                    }
                }
                p.tracks[dest].clips.extend(pieces);
            }
            pack_main(p, None);
        }

        Op::Duplicate { clips } => {
            let mut ids: Vec<Id> = Vec::new();
            for id in clips {
                for m in group(p, id)? {
                    if !ids.contains(&m) {
                        ids.push(m);
                    }
                }
            }
            let mut copies = Vec::new();
            for id in &ids {
                let (ti, ci) = locate(p, id)?;
                copies.push((p.tracks[ti].id.clone(), p.tracks[ti].clips[ci].clone()));
            }
            let end = copies.iter().map(|c| c.1.end()).max().unwrap_or(0);
            paste_clips(p, copies, end, created)?;
        }
        Op::Paste { track, at, clips } => {
            tidx(p, track)?;
            paste_clips(p, clips.iter().map(|c| (track.clone(), c.clone())).collect(), *at, created)?;
        }
        Op::DetachAudio { clip: id, id: aid } => {
            let (ti, ci) = locate(p, id)?;
            unlocked(p, ti)?;
            let v = p.tracks[ti].clips[ci].clone();
            let Source::Video { path, duration } = &v.source else {
                return Err(Error::invalid(format!("片段 {id} 是{}，只有视频片段能分离音频", v.source.label())));
            };
            if v.audio.volume == 0.0 {
                return Err(Error::invalid(format!("片段 {id} 已经静音了（分离过了？），没有声音可分")));
            }
            let mut a = Clip::new(Id::default(), Source::Audio { path: path.clone(), duration: *duration, stream: None }, v.start, v.src_in, v.src_out);
            a.name = format!("{}（声音）", crate::query::display_name(&v));
            (a.speed, a.reverse, a.disabled, a.audio) = (v.speed.clone(), v.reverse, v.disabled, v.audio.clone());
            a.keyframes.extend(v.keyframes.get(&crate::keyframe::Prop::Volume).map(|k| (crate::keyframe::Prop::Volume, k.clone())));
            let link = match &v.link {
                Some(l) => l.clone(),
                None => take_id(p, None, "g", created)?,
            };
            a.link = Some(link.clone());
            a.id = aid.clone().unwrap_or_default();
            let c = &mut p.tracks[ti].clips[ci];
            c.audio = AudioProps { volume: 0.0, ..Default::default() };
            c.keyframes.remove(&crate::keyframe::Prop::Volume);
            c.link = Some(link);
            let track = dest_track(p, None, &a, created)?;
            apply_one(p, &Op::AddClip { track, clip: a }, created)?;
        }

        Op::SetProject { path, value } => {
            if PROJECT_FIXED.iter().any(|x| path == x || path.starts_with(&format!("{x}/"))) {
                return Err(Error::invalid(format!("{path} 不能直接改")));
            }
            let was = p.settings.magnet;
            let rides = rides_of(p, &none);
            let (tracks, timelines) = (std::mem::take(&mut p.tracks), std::mem::take(&mut p.timelines));
            let mut head = p.clone();
            let set = set_json(&mut head, path, value, "草稿");
            (p.tracks, p.timelines) = (tracks, timelines);
            set?;
            (head.tracks, head.timelines) = (std::mem::take(&mut p.tracks), std::mem::take(&mut p.timelines));
            *p = head;
            if !was && p.settings.magnet {
                pack_main(p, None);
                carry(p, rides, &none, &no_split, created)?;
            }
        }
        Op::AddMarker { at, label, id } => {
            let id = take_id(p, id.as_ref(), "m", created)?;
            p.markers.push(Marker { id, at: (*at).max(0), label: label.clone(), color: None });
        }
        Op::SetMarker { marker, at, color } => {
            let m = p.markers.iter_mut().find(|m| &m.id == marker).ok_or_else(|| Error::not_found(format!("找不到标记 {marker}")))?;
            if let Some(at) = at {
                m.at = (*at).max(0);
            }
            if color.is_some() {
                m.color = *color;
            }
        }
        Op::RenameMarker { marker, label } => {
            p.markers.iter_mut().find(|m| &m.id == marker).ok_or_else(|| Error::not_found(format!("找不到标记 {marker}")))?.label = label.clone();
        }
        Op::RemoveMarker { marker } => {
            let i = p.markers.iter().position(|m| &m.id == marker).ok_or_else(|| Error::not_found(format!("找不到标记 {marker}")))?;
            p.markers.remove(i);
        }
    }
    copy_duck(p, &copies);
    normalize(p);
    Ok(())
}

impl Clip {
    pub fn new(id: Id, source: Source, start: Us, src_in: Us, src_out: Us) -> Clip {
        Clip { id, source, start, src_in, src_out, ..Default::default() }
    }

}

#[cfg(test)]
mod tests {
    use crate::error::ErrorCode;
    use crate::model::*;
    use crate::ops::{apply, Edge, Op};
    use crate::speed::{normalize_curve, CURVE_MAX, CURVE_MIN};
    use crate::time::{Fps, Us};

    fn assert_curve_in_bounds(c: &Clip) {
        let Speed::Curve(pts) = &c.speed else { panic!("期望曲线变速") };
        assert!(pts.len() >= 2 && pts[0][0] == 0.0 && pts[pts.len() - 1][0] == 1.0);
        assert!(pts.iter().all(|p| p[0].is_finite() && p[1].is_finite() && (CURVE_MIN..=CURVE_MAX).contains(&p[1])));
        assert!(pts.windows(2).all(|w| w[0][0] <= w[1][0]));
    }

    fn tenth_curve_project() -> (Project, Us) {
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        let mut c1 = Clip::new(
            Id("c1".into()),
            Source::Video { path: "a.mp4".into(), duration: Some(10_000_000) },
            0,
            0,
            10_000_000,
        );
        c1.speed = Speed::Curve(normalize_curve(&[[0.0, 0.1], [1.0, 0.1]]).unwrap());
        let total = c1.len();
        let mut c2 = Clip::new(
            Id("c2".into()),
            Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) },
            total,
            0,
            3_000_000,
        );
        c2.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
        p.tracks[0].clips = vec![c1, c2];
        (p, total)
    }

    #[test]
    fn curve_insert_freeze_overwrite_and_cut_range_preserve_seams_and_transition() {
        let (base, total) = tenth_curve_project();
        assert_eq!(total, 100_000_000);

        let ins = Clip::new(
            Id("ins".into()),
            Source::Video { path: "ins.mp4".into(), duration: Some(5_000_000) },
            0,
            0,
            2_000_000,
        );
        let after_ins = apply(&base, &[Op::InsertClip { track: Id("t1".into()), at: 66_667, clip: ins }])
            .expect("0.1x 曲线在 66667us 插入不应报重叠")
            .project;
        let clips = &after_ins.tracks[0].clips;
        assert_eq!(clips.len(), 4);
        assert_eq!(clips[0].end(), clips[1].start);
        assert_eq!(clips[1].end(), clips[2].start);
        assert_eq!(clips[2].end(), clips[3].start);
        assert_eq!(clips[3].start, total + 2_000_000);
        assert!(clips[3].transition.is_some(), "插入后后续转场不能丢失");
        assert_eq!(clips[0].src_out, clips[2].src_in, "源素材必须连续");
        assert_curve_in_bounds(&clips[0]);
        assert_curve_in_bounds(&clips[2]);

        let after_fz = apply(
            &base,
            &[Op::Freeze { clip: Id("c1".into()), at: 66_667, duration: 1_000_000, id: Some(Id("fz".into())) }],
        )
        .expect("0.1x 曲线在 66667us 定格不应报重叠")
        .project;
        let clips = &after_fz.tracks[0].clips;
        assert_eq!(clips.len(), 4);
        assert_eq!(clips[0].end(), clips[1].start);
        assert_eq!(clips[1].end(), clips[2].start);
        assert_eq!(clips[2].end(), clips[3].start);
        assert_eq!(clips[3].start, total + 1_000_000);
        assert!(clips[3].transition.is_some(), "定格后后续转场不能丢失");
        assert_eq!(clips[0].src_out, clips[2].src_in);

        let ov_mid = Clip::new(
            Id("ov".into()),
            Source::Video { path: "ov.mp4".into(), duration: Some(5_000_000) },
            0,
            0,
            66_667,
        );
        let after_ov = apply(&base, &[Op::OverwriteClip { track: Id("t1".into()), at: 100_000, clip: ov_mid }])
            .expect("0.1x 曲线被中段覆盖不应重叠或丢转场")
            .project;
        let clips = &after_ov.tracks[0].clips;
        assert_eq!(clips.len(), 4);
        assert_eq!((clips[0].start, clips[0].end()), (0, 100_000));
        assert_eq!((clips[1].start, clips[1].end()), (100_000, 166_667));
        assert_eq!((clips[2].start, clips[2].end()), (166_667, total));
        assert_eq!(clips[3].start, total);
        assert!(clips[3].transition.is_some(), "中段覆盖后后续转场不能丢失");
        assert_curve_in_bounds(&clips[0]);
        assert_curve_in_bounds(&clips[2]);

        let ov_head = Clip::new(
            Id("ovh".into()),
            Source::Video { path: "ov.mp4".into(), duration: Some(5_000_000) },
            0,
            0,
            66_667,
        );
        let after_ovh = apply(&base, &[Op::OverwriteClip { track: Id("t1".into()), at: 0, clip: ov_head }])
            .expect("0.1x 曲线被开头覆盖应保末端与转场")
            .project;
        let clips = &after_ovh.tracks[0].clips;
        assert_eq!(clips.len(), 3);
        assert_eq!((clips[1].start, clips[1].end()), (66_667, total));
        assert!(clips[2].transition.is_some());

        let after_cr = apply(&base, &[Op::CutRange { start: 100_000, end: 166_667 }])
            .expect("0.1x 曲线 CutRange 中段不应重叠或丢转场")
            .project;
        let clips = &after_cr.tracks[0].clips;
        assert_eq!(clips.len(), 3);
        assert_eq!((clips[0].start, clips[0].end()), (0, 100_000));
        assert_eq!((clips[1].start, clips[1].end()), (100_000, total - 66_667));
        assert_eq!(clips[2].start, total - 66_667);
        assert!(clips[2].transition.is_some(), "CutRange 中段后后续转场不能丢失");

        let after_cr_head = apply(&base, &[Op::CutRange { start: 0, end: 66_667 }])
            .expect("0.1x 曲线 CutRange 开头应保末端紧贴与转场")
            .project;
        let clips = &after_cr_head.tracks[0].clips;
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].start, clips[0].end()), (0, total - 66_667));
        assert_eq!(clips[1].start, total - 66_667);
        assert!(clips[1].transition.is_some(), "CutRange 开头后后续转场不能丢失");
    }

    #[test]
    fn curve_invalid_and_unconventional_operations_fail_cleanly() {
        let (base, total) = tenth_curve_project();

        for at in [-1, 0, total, total + 1] {
            let err = apply(&base, &[Op::Split { clip: Id("c1".into()), at }]).unwrap_err();
            assert_eq!(err.code, ErrorCode::Invalid);
        }

        let err = apply(&base, &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: total - 33_332, ripple: false }]).unwrap_err();
        assert_eq!(err.code, ErrorCode::Invalid);
        let err = apply(&base, &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to: 33_332, ripple: false }]).unwrap_err();
        assert_eq!(err.code, ErrorCode::Invalid);

        let err = apply(&base, &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to: total + 1, ripple: true }]).unwrap_err();
        assert_eq!(err.code, ErrorCode::Invalid);
        assert!(err.message.contains("素材不够"), "实际错误：{}", err.message);

        let err = apply(&base, &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: -1, ripple: false }]).unwrap_err();
        assert_eq!(err.code, ErrorCode::Invalid);

        let mut tiny = Project::new(1080, 1920, Fps::new(30, 1));
        tiny.settings.magnet = false;
        let mut tc = Clip::new(
            Id("t".into()),
            Source::Video { path: "a.mp4".into(), duration: Some(10) },
            0,
            0,
            1,
        );
        tc.speed = Speed::Curve(vec![[0.0, 0.1], [1.0, 0.1]]);
        assert_eq!(tc.len(), 10);
        tiny.tracks[0].clips.push(tc);
        assert_eq!(apply(&tiny, &[Op::Split { clip: Id("t".into()), at: 5 }]).unwrap_err().code, ErrorCode::Invalid);
        let ins = Clip::new(Id("x".into()), Source::Video { path: "b.mp4".into(), duration: Some(1_000_000) }, 0, 0, 100_000);
        assert_eq!(apply(&tiny, &[Op::InsertClip { track: Id("t1".into()), at: 5, clip: ins }]).unwrap_err().code, ErrorCode::Invalid);
        assert_eq!(apply(&tiny, &[Op::Freeze { clip: Id("t".into()), at: 5, duration: 100_000, id: None }]).unwrap_err().code, ErrorCode::Invalid);

        let bad_curves: Vec<Vec<[f64; 2]>> = vec![
            vec![[0.0, 0.05], [1.0, 1.0]],
            vec![[0.0, 10.5], [1.0, 1.0]],
            vec![[0.1, 1.0], [1.0, 1.0]],
            vec![[0.0, 1.0], [0.9, 1.0]],
            vec![[0.0, 1.0], [0.7, 2.0], [0.3, 2.0], [1.0, 1.0]],
            vec![[0.0, f64::NAN], [1.0, 1.0]],
        ];
        for pts in bad_curves {
            let p = Project::new(1080, 1920, Fps::new(30, 1));
            let mut c = Clip::new(Id("bad".into()), Source::Video { path: "a.mp4".into(), duration: Some(10_000_000) }, 0, 0, 5_000_000);
            c.speed = Speed::Curve(pts.clone());
            let res = apply(&p, &[Op::AddClip { track: Id("t1".into()), clip: c.clone() }]);
            assert!(res.is_err(), "非法曲线 {pts:?} 应当被拒绝");

            let mut dirty = Project::new(1080, 1920, Fps::new(30, 1));
            dirty.settings.magnet = false;
            dirty.tracks[0].clips.push(c);
            let split_res = apply(&dirty, &[Op::Split { clip: Id("bad".into()), at: 1_000_000 }]);
            assert!(split_res.is_err(), "脏曲线 {pts:?} Split 应当失败");
            let trim_res = apply(&dirty, &[Op::Trim { clip: Id("bad".into()), edge: Edge::Start, to: 100_000, ripple: false }]);
            assert!(trim_res.is_err(), "脏曲线 {pts:?} Trim 应当失败");
        }

        let mut locked = base.clone();
        locked.tracks[0].locked = true;
        assert_eq!(apply(&locked, &[Op::Split { clip: Id("c1".into()), at: 66_667 }]).unwrap_err().code, ErrorCode::Locked);
        assert_eq!(apply(&locked, &[Op::Trim { clip: Id("c1".into()), edge: Edge::Start, to: 66_667, ripple: false }]).unwrap_err().code, ErrorCode::Locked);

        let mut linked = base.clone();
        linked.tracks[0].clips[0].link = Some(Id("g1".into()));
        let mut atrack = Track::new(Id("a1".into()), TrackKind::Audio);
        let mut ac = Clip::new(Id("ac1".into()), Source::Audio { path: "a.mp4".into(), duration: Some(10_000_000), stream: None }, 0, 0, 10_000_000);
        ac.speed = Speed::Curve(vec![[0.0, 0.1], [1.0, 0.1]]);
        ac.link = Some(Id("g1".into()));
        atrack.clips.push(ac);
        linked.tracks.push(atrack);
        let split_linked = apply(&linked, &[Op::Split { clip: Id("c1".into()), at: 66_667 }]).unwrap().project;
        assert_eq!(split_linked.tracks[0].clips[0].end(), split_linked.tracks[1].clips[0].end());
        assert_eq!(split_linked.tracks[0].clips[1].end(), total);
        assert_eq!(split_linked.tracks[1].clips[1].end(), total);
        assert!(split_linked.tracks[0].clips[2].transition.is_some());
    }

    #[test]
    fn constant_tenth_speed_overwrite_preserves_end_and_transition() {
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        let mut c1 = Clip::new(
            Id("c1".into()),
            Source::Video { path: "a.mp4".into(), duration: Some(10_000_000) },
            0,
            0,
            10_000_000,
        );
        c1.speed = Speed::Constant(0.1);
        let total = c1.len();
        assert_eq!(total, 100_000_000);
        let mut c2 = Clip::new(
            Id("c2".into()),
            Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) },
            total,
            0,
            3_000_000,
        );
        c2.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
        p.tracks[0].clips = vec![c1, c2];

        let ov = Clip::new(
            Id("ov".into()),
            Source::Video { path: "ov.mp4".into(), duration: Some(5_000_000) },
            0,
            0,
            66_667,
        );
        let after = apply(&p, &[Op::OverwriteClip { track: Id("t1".into()), at: 100_000, clip: ov }])
            .expect("恒速 0.1x 被中段覆盖应成功")
            .project;
        let clips = &after.tracks[0].clips;
        assert_eq!(clips.len(), 4);
        assert_eq!((clips[0].start, clips[0].end()), (0, 100_000));
        assert_eq!((clips[1].start, clips[1].end()), (100_000, 166_660));
        assert_eq!((clips[2].start, clips[2].end()), (166_660, 100_000_000));
        assert_eq!(clips[3].start, 100_000_000);
        assert_eq!(clips[3].transition.as_ref().map(|t| t.duration), Some(500_000), "恒速右段末端叠化不能被清掉");
        let fps = Fps::new(30, 1);
        for (k, id) in [(3, "ov"), (4, "ov"), (5, clips[2].id.as_str())] {
            let ls = crate::query::layers_at(&after, fps.time_of(k));
            assert_eq!(ls.iter().map(|l| l.clip.as_str()).collect::<Vec<_>>(), [id], "第 {k} 帧该是 {id}");
        }
    }

    #[test]
    fn extend_long_curve_not_enough_never_overflows() {
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        let mut c1 = Clip::new(
            Id("c1".into()),
            Source::Video { path: "long.mp4".into(), duration: Some(2_000_003_333) },
            0,
            0,
            1_000_000_000,
        );
        c1.speed = Speed::Curve(vec![[0.0, 0.1], [1.0, 0.1]]);
        p.tracks[0].clips = vec![c1];

        let err = apply(
            &p,
            &[Op::Trim { clip: Id("c1".into()), edge: Edge::End, to: 20_000_033_334, ripple: false }],
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Invalid);
        assert!(err.message.contains("素材不够"), "实际错误：{}", err.message);
        assert!(!err.message.contains('-'), "错误时长不能溢出成负值：{}", err.message);
    }
}
