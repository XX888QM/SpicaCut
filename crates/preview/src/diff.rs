
use std::collections::HashMap;
use yunxin_core::{Clip, Project, Track, Us};

pub fn changed_ranges(old: &Project, new: &Project) -> Option<Vec<(Us, Us)>> {
    let ids = |p: &Project| p.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    if old.stage != new.stage || old.fonts != new.fonts || ids(old) != ids(new) {
        return None;
    }
    let pad = old.tracks.iter().chain(&new.tracks).flat_map(|t| &t.clips).filter_map(|c| c.transition.as_ref()).map(|t| t.duration / 2 + 1).max().unwrap_or(0);
    let mut out = Vec::new();
    let mut span = |c: &Clip| out.push((c.start - pad, c.end() + pad));
    let look = |t: &Track| (t.kind, t.hidden, t.main, t.caption_style.clone());
    for (a, b) in old.tracks.iter().zip(&new.tracks) {
        if look(a) != look(b) {
            a.clips.iter().chain(&b.clips).for_each(&mut span);
            continue;
        }
        let olds: HashMap<_, _> = a.clips.iter().map(|c| (&c.id, c)).collect();
        let news: HashMap<_, _> = b.clips.iter().map(|c| (&c.id, c)).collect();
        for c in &a.clips {
            if news.get(&c.id) != Some(&c) {
                span(c);
            }
        }
        for c in &b.clips {
            if olds.get(&c.id) != Some(&c) {
                span(c);
            }
        }
    }
    out.sort_unstable();
    let mut merged: Vec<(Us, Us)> = Vec::new();
    for (s, e) in out {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s.max(0), e)),
        }
    }
    Some(merged)
}
