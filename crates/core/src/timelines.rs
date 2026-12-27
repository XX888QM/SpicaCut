
use crate::edit::{all_ids, fresh_id, take_id, Ids};
use crate::error::{Error, Result};
use crate::model::*;
use crate::ops::Op;
use std::collections::{HashMap, HashSet};

pub const TIMELINES_MAX: usize = 20;

pub fn timeline_name(name: &str) -> Result<String> {
    let one: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let clean: String = one.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    if clean.is_empty() {
        return Err(Error::invalid("时间线要有个名字"));
    }
    Ok(clean)
}

fn numbered(n: usize) -> String {
    format!("时间线{n:02}")
}

impl Project {
    pub fn active_timeline(&self) -> Option<usize> {
        self.timelines.iter().position(|t| t.body.is_none())
    }

    pub fn timeline_project(&self, id: &Id) -> Result<Project> {
        let mut p = self.clone();
        let j = index(&p, id)?;
        switch_to(&mut p, j);
        p.timelines.clear();
        Ok(p)
    }

    pub fn push_timeline(&mut self, name: &str, other: Project) -> Result<Id> {
        let name = timeline_name(name)?;
        room(self)?;
        let mut p = self.clone();
        ensure_list(&mut p)?;
        let mut body = TimelineBody { stage: other.stage, settings: other.settings, tracks: other.tracks, markers: other.markers, cover: other.cover };
        reid(&mut p, &mut body.tracks, &mut body.markers, None)?;
        let id = fresh_id(&mut p, "tl")?;
        p.timelines.push(Timeline { id: id.clone(), name, body: Some(Box::new(body)) });
        crate::edit::validate(&p)?;
        *self = p;
        Ok(id)
    }

    pub fn all_clips(&self) -> Vec<&Clip> {
        fn walk<'a>(tracks: &'a [Track], out: &mut Vec<&'a Clip>) {
            for c in tracks.iter().flat_map(|t| &t.clips) {
                out.push(c);
                if let (None, Source::Compound { tracks }) = (&c.timeline, &c.source) {
                    walk(tracks, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.tracks, &mut out);
        for b in self.timelines.iter().filter_map(|t| t.body.as_deref()) {
            walk(&b.tracks, &mut out);
        }
        out
    }

    pub fn all_markers(&self) -> impl Iterator<Item = &Marker> {
        self.markers.iter().chain(self.timelines.iter().filter_map(|t| t.body.as_deref()).flat_map(|b| &b.markers))
    }

    pub fn id_taken(&self, id: &str) -> bool {
        crate::edit::all_ids(self).contains(&Id(id.to_string()))
    }

    pub fn refresh_nested(&mut self, id: &Id) {
        let Some(now) = tracks_of(self, id).map(<[Track]>::to_vec) else { return };
        refresh(&mut self.tracks, id, &now);
        for b in self.timelines.iter_mut().filter_map(|t| t.body.as_mut()) {
            refresh(&mut b.tracks, id, &now);
        }
    }
}

fn index(p: &Project, id: &Id) -> Result<usize> {
    p.timelines.iter().position(|t| &t.id == id).ok_or_else(|| Error::not_found(format!("找不到时间线 {id}")))
}

fn tracks_of<'a>(p: &'a Project, id: &Id) -> Option<&'a [Track]> {
    p.timelines.iter().find(|t| &t.id == id).map(|t| t.body.as_ref().map_or(&p.tracks[..], |b| &b.tracks[..]))
}

fn room(p: &Project) -> Result<()> {
    if p.timelines.len().max(1) >= TIMELINES_MAX {
        return Err(Error::invalid(format!("一个草稿最多 {TIMELINES_MAX} 条时间线")));
    }
    Ok(())
}

fn ensure_list(p: &mut Project) -> Result<()> {
    if p.timelines.is_empty() {
        let id = fresh_id(p, "tl")?;
        p.timelines.push(Timeline { id, name: numbered(1), body: None });
    }
    Ok(())
}

fn take_body(p: &mut Project) -> TimelineBody {
    TimelineBody { stage: p.stage.clone(), settings: p.settings, tracks: std::mem::take(&mut p.tracks), markers: std::mem::take(&mut p.markers), cover: p.cover.take() }
}

fn put_body(p: &mut Project, b: TimelineBody) {
    (p.stage, p.settings, p.tracks, p.markers, p.cover) = (b.stage, b.settings, b.tracks, b.markers, b.cover);
}

fn switch_to(p: &mut Project, j: usize) {
    let Some(a) = p.active_timeline().filter(|a| *a != j) else { return };
    let id = p.timelines[a].id.clone();
    p.refresh_nested(&id);
    let mine = take_body(p);
    if let Some(theirs) = p.timelines[j].body.take() {
        put_body(p, *theirs);
    }
    p.timelines[a].body = Some(Box::new(mine));
}

fn refresh(tracks: &mut [Track], id: &Id, now: &[Track]) {
    for c in tracks.iter_mut().flat_map(|t| &mut t.clips) {
        if c.timeline.as_ref() == Some(id) {
            c.source = Source::Compound { tracks: now.to_vec() };
        } else if let Source::Compound { tracks } = &mut c.source {
            refresh(tracks, id, now);
        }
    }
}

fn untag<'a>(tracks: &'a mut [Track], id: &Id, detached: &mut Vec<&'a mut [Track]>) {
    for c in tracks.iter_mut().flat_map(|t| &mut t.clips) {
        if c.timeline.as_ref() == Some(id) {
            c.timeline = None;
            if let Source::Compound { tracks } = &mut c.source {
                detached.push(tracks);
            }
        } else if let Source::Compound { tracks } = &mut c.source {
            untag(tracks, id, detached);
        }
    }
}

pub(crate) fn reaches(p: &Project, tracks: &[Track], target: &Id, seen: &mut HashSet<Id>) -> bool {
    tracks.iter().flat_map(|t| &t.clips).any(|c| match (&c.timeline, &c.source) {
        (Some(x), _) if x == target => true,
        (Some(x), _) => seen.insert(x.clone()) && tracks_of(p, x).is_some_and(|ts| reaches(p, ts, target, seen)),
        (None, Source::Compound { tracks }) => reaches(p, tracks, target, seen),
        _ => false,
    })
}

pub(crate) fn reid(p: &mut Project, tracks: &mut [Track], markers: &mut [Marker], opening: Option<&Id>) -> Result<HashMap<Id, Id>> {
    let mut taken = all_ids(p);
    let used = opening.map(|id| {
        taken.insert(id.clone());
        let outside = taken.clone();
        crate::edit::collect_ids(tracks, &mut taken);
        outside
    });
    assign_ids(&mut p.next_id, &taken, tracks, markers, used, p.meta.contains_key("duck"))
}

fn assign_ids(next_id: &mut u64, taken: &Ids, tracks: &mut [Track], markers: &mut [Marker], mut used: Option<Ids>, copy_audio: bool) -> Result<HashMap<Id, Id>> {
    let mut copies = HashMap::new();
    let mut next = |prefix: &str, old: &Id| {
        if !old.0.is_empty() && used.as_mut().is_some_and(|ids| ids.insert(old.clone())) {
            return Ok(old.clone());
        }
        let id = crate::edit::next_free_id(next_id, taken, prefix)?;
        if prefix == "c" && copy_audio {
            copies.insert(old.clone(), id.clone());
        }
        Ok(id)
    };
    let mut links: HashMap<Id, Id> = HashMap::new();
    fn walk(tracks: &mut [Track], next: &mut dyn FnMut(&str, &Id) -> Result<Id>, links: &mut HashMap<Id, Id>) -> Result<()> {
        for t in tracks {
            t.id = next("t", &t.id)?;
            for c in &mut t.clips {
                c.id = next("c", &c.id)?;
                if let Some(l) = c.link.take() {
                    let link = match links.get(&l) {
                        Some(id) => id.clone(),
                        None => {
                            let id = next("g", &l)?;
                            links.insert(l, id.clone());
                            id
                        }
                    };
                    c.link = Some(link);
                }
                if let (None, Source::Compound { tracks }) = (&c.timeline, &mut c.source) {
                    walk(tracks, next, links)?;
                }
            }
        }
        Ok(())
    }
    walk(tracks, &mut next, &mut links)?;
    for m in markers {
        m.id = next("m", &m.id)?;
    }
    Ok(copies)
}

pub(crate) fn apply_op(p: &mut Project, op: &Op, created: &mut Vec<Id>) -> Result<()> {
    match op {
        Op::AddTimeline { name, id } => {
            room(p)?;
            ensure_list(p)?;
            let names: Vec<&str> = p.timelines.iter().map(|t| t.name.as_str()).collect();
            let name = match name {
                Some(n) => timeline_name(n)?,
                None => (names.len() + 1..).map(numbered).find(|n| !names.contains(&n.as_str())).unwrap_or_default(),
            };
            let id = take_id(p, id.as_ref(), "tl", created)?;
            let mut main = Track::new(fresh_id(p, "t")?, TrackKind::Video);
            main.main = true;
            let body = TimelineBody { stage: p.stage.clone(), settings: p.settings, tracks: vec![main], markers: Vec::new(), cover: None };
            p.timelines.push(Timeline { id, name, body: Some(Box::new(body)) });
            switch_to(p, p.timelines.len() - 1);
        }
        Op::DuplicateTimeline { timeline, name, id } => {
            room(p)?;
            ensure_list(p)?;
            let j = match timeline {
                Some(t) => index(p, t)?,
                None => p.active_timeline().unwrap_or(0),
            };
            let mut body = match &p.timelines[j].body {
                Some(b) => (**b).clone(),
                None => TimelineBody { stage: p.stage.clone(), settings: p.settings, tracks: p.tracks.clone(), markers: p.markers.clone(), cover: p.cover.clone() },
            };
            let copies = reid(p, &mut body.tracks, &mut body.markers, None)?;
            crate::edit::copy_duck(p, &copies);
            let names: Vec<&str> = p.timelines.iter().map(|t| t.name.as_str()).collect();
            let copy = format!("{} 副本", p.timelines[j].name);
            let name = match name {
                Some(n) => timeline_name(n)?,
                None if names.contains(&copy.as_str()) => (2..).map(|n| format!("{copy} {n:02}")).find(|n| !names.contains(&n.as_str())).unwrap_or_default(),
                None => copy,
            };
            let name = timeline_name(&name)?;
            let id = take_id(p, id.as_ref(), "tl", created)?;
            p.timelines.push(Timeline { id, name, body: Some(Box::new(body)) });
            switch_to(p, p.timelines.len() - 1);
        }
        Op::RenameTimeline { timeline, name } => {
            let name = timeline_name(name)?;
            let j = match timeline {
                Some(t) => index(p, t)?,
                None => {
                    ensure_list(p)?;
                    p.active_timeline().unwrap_or(0)
                }
            };
            p.timelines[j].name = name;
        }
        Op::RemoveTimeline { timeline } => {
            let j = index(p, timeline)?;
            if p.timelines.len() < 2 {
                return Err(Error::invalid("只剩这一条时间线，不能删"));
            }
            if p.active_timeline() == Some(j) {
                switch_to(p, if j + 1 < p.timelines.len() { j + 1 } else { j - 1 });
            }
            let gone = p.timelines.remove(j);
            let taken = all_ids(p);
            let mut detached = Vec::new();
            untag(&mut p.tracks, &gone.id, &mut detached);
            for b in p.timelines.iter_mut().filter_map(|t| t.body.as_mut()) {
                untag(&mut b.tracks, &gone.id, &mut detached);
            }
            let mut copies = Vec::new();
            for tracks in detached.into_iter().skip(1) {
                copies.push(assign_ids(&mut p.next_id, &taken, tracks, &mut [], None, p.meta.contains_key("duck"))?);
            }
            for ids in copies {
                crate::edit::copy_duck(p, &ids);
            }
        }
        Op::SwitchTimeline { timeline } => {
            let j = index(p, timeline)?;
            switch_to(p, j);
        }
        Op::MoveTimeline { timeline, to } => {
            let j = index(p, timeline)?;
            let t = p.timelines.remove(j);
            let to = (*to).min(p.timelines.len());
            p.timelines.insert(to, t);
        }
        Op::OpenCompound { clip, id } => {
            let (ti, ci) = crate::edit::locate(p, clip)?;
            crate::edit::unlocked(p, ti)?;
            let c = &p.tracks[ti].clips[ci];
            if let Some(timeline) = &c.timeline {
                return Err(Error::invalid(format!("片段 {clip} 已经引用时间线 {timeline}，用 switch_timeline 切过去")));
            }
            let Source::Compound { tracks } = &c.source else {
                return Err(Error::invalid(format!("片段 {clip} 不是复合片段")));
            };
            room(p)?;
            if p.active_timeline().is_some_and(|a| reaches(p, tracks, &p.timelines[a].id, &mut HashSet::new())) {
                return Err(Error::invalid("复合片段里面引用了当前时间线，不能套成圈"));
            }
            let name = timeline_name(&c.name).unwrap_or_else(|_| "复合片段".into());
            let id = take_id(p, id.as_ref(), "tl", created)?;
            ensure_list(p)?;
            if p.timelines[0].id == id {
                p.timelines[0].id = fresh_id(p, "tl")?;
            }
            let Source::Compound { tracks } = &mut p.tracks[ti].clips[ci].source else { unreachable!() };
            let mut body = TimelineBody {
                stage: p.stage.clone(), settings: p.settings, tracks: std::mem::take(tracks), markers: Vec::new(), cover: None,
            };
            if !body.tracks.iter().any(|t| t.main) {
                if let Some(track) = body.tracks.iter_mut().find(|t| t.kind == TrackKind::Video) {
                    track.main = true;
                }
            }
            reid(p, &mut body.tracks, &mut body.markers, Some(&id))?;
            let outer = &mut p.tracks[ti].clips[ci];
            outer.source = Source::Compound { tracks: body.tracks.clone() };
            outer.timeline = Some(id.clone());
            p.timelines.push(Timeline { id, name, body: Some(Box::new(body)) });
            switch_to(p, p.timelines.len() - 1);
        }
        Op::NestTimeline { timeline, track, at, id } => {
            let j = index(p, timeline)?;
            let a = p.active_timeline().unwrap_or(j);
            let (me, it) = (&p.timelines[a], &p.timelines[j]);
            let Some(body) = it.body.as_ref().filter(|_| j != a) else {
                return Err(Error::invalid("时间线不能放进它自己里面"));
            };
            if reaches(p, &body.tracks, &me.id, &mut HashSet::new()) {
                return Err(Error::invalid(format!("「{}」里（某一层）放着眼前这条「{}」，再放进来就套成圈了", it.name, me.name)));
            }
            let len = crate::query::tracks_end(&body.tracks);
            if len <= 0 {
                return Err(Error::invalid(format!("时间线「{}」是空的，没东西可放", it.name)));
            }
            let mut c = Clip::new(id.clone().unwrap_or_default(), Source::Compound { tracks: body.tracks.clone() }, (*at).max(0), 0, len);
            c.name = it.name.clone();
            c.timeline = Some(timeline.clone());
            let track = match track {
                Some(t) => t.clone(),
                None => p.tracks.iter().find(|t| t.main).map(|t| t.id.clone()).ok_or_else(|| Error::invalid("眼前这条时间线没有主轨，给个 track"))?,
            };
            crate::edit::apply_one(p, &Op::AddClip { track, clip: c }, created)?;
        }
        _ => unreachable!("不是时间线的操作"),
    }
    Ok(())
}

pub(crate) fn validate(p: &Project) -> Result<()> {
    if p.timelines.is_empty() {
        return Ok(());
    }
    let shown: Vec<&Timeline> = p.timelines.iter().filter(|t| t.body.is_none()).collect();
    let [me] = shown[..] else {
        return Err(Error::invalid(format!("时间线表坏了：要正好一条是眼前的，现在有 {} 条", shown.len())));
    };
    if p.timelines.len() > TIMELINES_MAX {
        return Err(Error::invalid(format!("一个草稿最多 {TIMELINES_MAX} 条时间线")));
    }
    let mut others: Ids = HashSet::new();
    for t in &p.timelines {
        if t.id.0.is_empty() || !others.insert(t.id.clone()) {
            return Err(Error::invalid(format!("时间线 id「{}」重复了或是空的", t.id)));
        }
        if let Some(b) = &t.body {
            others.extend(b.tracks.iter().flat_map(|t| std::iter::once(&t.id).chain(t.clips.iter().map(|c| &c.id))).cloned());
            others.extend(b.markers.iter().map(|m| m.id.clone()));
        }
    }
    let mine = p.tracks.iter().flat_map(|t| std::iter::once(&t.id).chain(t.clips.iter().map(|c| &c.id))).chain(p.markers.iter().map(|m| &m.id));
    for id in mine {
        if others.contains(id) {
            return Err(Error::invalid(format!("id {id} 跟别的时间线里的重复了")));
        }
    }
    if reaches(p, &p.tracks, &me.id, &mut HashSet::new()) {
        return Err(Error::invalid(format!("时间线「{}」不能（隔几层）放着它自己", me.name)));
    }
    Ok(())
}
