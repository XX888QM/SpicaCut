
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

#[cfg(test)]
mod tests {
    use super::*;
    use yunxin_core::{secs, Editor, Fps, Op};

    #[test]
    fn only_touched_clips_are_dirty() {
        let mut ed = Editor::new(Project::new(1080, 1920, Fps::new(30, 1)));
        let main = ed.project.tracks[0].id.clone();
        let solid = |start: f64, len: f64| {
            serde_json::from_value::<Clip>(serde_json::json!({
                "source": {"type": "solid", "color": "#FF0000"},
                "start": secs(start), "src_in": 0, "src_out": secs(len)
            }))
            .unwrap()
        };
        ed.apply(&[Op::AddClip { track: main.clone(), clip: solid(0.0, 2.0) }, Op::AddClip { track: main.clone(), clip: solid(2.0, 3.0) }], "加").unwrap();
        let before = ed.project.clone();
        let second = before.tracks[0].clips[1].id.clone();
        ed.apply(&[Op::Set { clip: second, path: "/visual/opacity".into(), value: serde_json::json!(0.5) }], "改").unwrap();
        assert_eq!(changed_ranges(&before, &ed.project), Some(vec![(secs(2.0), secs(5.0))]));
        assert_eq!(changed_ranges(&before, &before), Some(vec![]));
        let mut wider = before.clone();
        wider.stage.width = 720;
        assert_eq!(changed_ranges(&before, &wider), None);
    }
}
