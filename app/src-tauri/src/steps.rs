
use crate::editor::{By, Changed, Sessions};
use crate::error::{CmdError, Res};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Steps {
    pub steps: Vec<Step>,
    pub at: usize,
}

pub fn step_of(label: &str) -> Step {
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    let (op, count) = match label.split_once(" 等 ") {
        Some((op, rest)) if plain(op) => (Some(op), rest.strip_suffix(" 步").and_then(|n| n.parse().ok())),
        _ if plain(label) => (Some(label), Some(1)),
        _ => (None, Some(1)),
    };
    Step { label: label.into(), op: op.map(str::to_string), count: count.unwrap_or(1) }
}

pub fn label_of(before: &yunxin_core::Project, ops: &[yunxin_core::Op]) -> String {
    use yunxin_core::{Op, Prop};
    let frame = before.stage.fps.frame_us();
    let had = |clip: &yunxin_core::Id, prop: &Prop, at: i64| {
        yunxin_core::query::find_clip(before, clip).is_some_and(|(_, c)| {
            let m = c.moment_at(at);
            c.keyframes.get(prop).is_some_and(|ks| ks.iter().any(|k| (k.at - m).abs() < (frame / 2).max(1)))
        })
    };
    let kf = |vol: bool, what: &str| match (vol, what) {
        (true, "add") => "add_volume_point".to_string(),
        (true, w) => format!("{w}_volume_point"),
        (false, "add") => "set_keyframe".into(),
        (false, "remove") => "remove_keyframe".into(),
        (false, w) => format!("{w}_keyframe"),
    };
    let name = |o: &Op| serde_json::to_value(o).ok().and_then(|v| v.get("op")?.as_str().map(str::to_string)).unwrap_or_default();
    let mut things: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ops.len() {
        match (&ops[i], ops.get(i + 1)) {
            (Op::RemoveKeyframe { clip, prop, at }, Some(Op::SetKeyframe { clip: c2, prop: p2, at: a2, .. })) if clip == c2 && prop == p2 && at != a2 => {
                things.push(kf(*prop == Prop::Volume, "move"));
                i += 2;
                continue;
            }
            (Op::SetKeyframe { clip, prop, at, .. }, _) => things.push(kf(*prop == Prop::Volume, if had(clip, prop, *at) { "change" } else { "add" })),
            (Op::RemoveKeyframe { prop, .. }, _) => things.push(kf(*prop == Prop::Volume, "remove")),
            (Op::Set { path, value, .. }, _) => things.push(match path.as_str() {
                "/audio/volume" => "set_volume".into(),
                "/audio/muted" if value.as_bool() == Some(true) => "mute_clip".into(),
                "/audio/muted" => "unmute_clip".into(),
                "/audio/fade_in" | "/audio/fade_out" => "set_fade".into(),
                "/name" => "rename_clip".into(),
                _ => "set".into(),
            }),
            (o, _) => things.push(name(o)),
        }
        i += 1;
    }
    if things.len() > 1 {
        things.retain(|t| t != "add_track");
    }
    match things.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        many => format!("{} 等 {} 步", many[0], many.len()),
    }
}

pub fn list(s: &Sessions, id: &str) -> Res<Steps> {
    Ok(s.with(id, By::Ui, |se| {
        let (undo, redo) = se.editor.history();
        let steps = undo.iter().chain(redo.iter().rev()).map(|x| step_of(&x.label)).collect();
        Ok(Steps { steps, at: undo.len() })
    })?
    .0)
}

pub fn go(s: &Sessions, id: &str, at: usize) -> Res<Changed> {
    let now = list(s, id)?;
    if at > now.steps.len() {
        return Err(CmdError::invalid(format!("一共只有 {} 步", now.steps.len())));
    }
    let by = if at < now.at { By::Undo } else { By::Redo };
    Ok(s.with(id, by, |se| {
        while se.editor.depth() > at {
            se.undo()?;
        }
        while se.editor.depth() < at && se.editor.can_redo() {
            se.redo()?;
        }
        Ok(())
    })?
    .1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::Store;
    use serde_json::{json, Value};
    use std::sync::Arc;

    #[test]
    fn labels_split_into_op_and_count() {
        assert_eq!(step_of("split"), Step { label: "split".into(), op: Some("split".into()), count: 1 });
        assert_eq!(step_of("set 等 3 步"), Step { label: "set 等 3 步".into(), op: Some("set".into()), count: 3 });
        assert_eq!(step_of("一键成片").op, None);
        assert_eq!(step_of("AI 改时间线").op, None);
        assert_eq!(step_of("").op, None);
    }

    #[test]
    fn labels_name_what_was_done() {
        use yunxin_core::{apply, Op};
        let ops = |v: Value| -> Vec<Op> { serde_json::from_value(v).unwrap() };
        let p = yunxin_core::Project::new(1080, 1920, yunxin_core::Fps::new(30, 1));
        let main = p.tracks[0].id.0.clone();
        let p = apply(&p, &ops(json!([
            {"op": "add_clip", "track": main, "clip": {"id": "v", "start": 0, "src_in": 0, "src_out": 4000000, "source": {"type": "video", "path": "a.mp4", "duration": 9000000}}},
            {"op": "set_keyframe", "clip": "v", "prop": "volume", "at": 1000000, "value": 0.5},
            {"op": "set_keyframe", "clip": "v", "prop": "x", "at": 1000000, "value": 10.0},
        ]))).unwrap().project;
        let l = |v: Value| label_of(&p, &ops(v));
        assert_eq!(l(json!([{"op": "remove_keyframe", "clip": "v", "prop": "volume", "at": 1000000}, {"op": "set_keyframe", "clip": "v", "prop": "volume", "at": 1500000, "value": 0.3}])), "move_volume_point");
        assert_eq!(l(json!([{"op": "set_keyframe", "clip": "v", "prop": "volume", "at": 1000000, "value": 0.3}])), "change_volume_point");
        assert_eq!(l(json!([{"op": "set_keyframe", "clip": "v", "prop": "volume", "at": 2000000, "value": 0.3}])), "add_volume_point");
        assert_eq!(l(json!([{"op": "remove_keyframe", "clip": "v", "prop": "volume", "at": 1000000}])), "remove_volume_point");
        assert_eq!(l(json!([{"op": "remove_keyframe", "clip": "v", "prop": "x", "at": 1000000}, {"op": "set_keyframe", "clip": "v", "prop": "x", "at": 2000000, "value": 10.0}])), "move_keyframe");
        assert_eq!(l(json!([{"op": "set_keyframe", "clip": "v", "prop": "x", "at": 1000000, "value": 3.0}])), "change_keyframe");
        assert_eq!(l(json!([{"op": "set_keyframe", "clip": "v", "prop": "x", "at": 3000000, "value": 3.0}])), "set_keyframe");
        assert_eq!(l(json!([{"op": "set_keyframe", "clip": "v", "prop": "volume", "at": 1000000, "value": 0.3}, {"op": "set_keyframe", "clip": "v", "prop": "volume", "at": 1000000, "value": 0.3}])), "change_volume_point 等 2 步");
        assert_eq!(l(json!([{"op": "set", "clip": "v", "path": "/audio/volume", "value": 0.5}])), "set_volume");
        assert_eq!(l(json!([{"op": "set", "clip": "v", "path": "/audio/muted", "value": true}])), "mute_clip");
        assert_eq!(l(json!([{"op": "set", "clip": "v", "path": "/audio/muted", "value": false}])), "unmute_clip");
        assert_eq!(l(json!([{"op": "set", "clip": "v", "path": "/visual/opacity", "value": 0.5}])), "set");
        assert_eq!(l(json!([{"op": "add_track", "kind": "audio", "id": "tn"}, {"op": "add_clip", "track": "tn", "clip": {"start": 0, "src_out": 1, "source": {"type": "audio", "path": "a.m4a"}}}])), "add_clip");
        assert_eq!(l(json!([{"op": "add_track", "kind": "audio"}])), "add_track");
        assert_eq!(step_of(&l(json!([{"op": "split", "clip": "v", "at": 1}, {"op": "split", "clip": "v", "at": 2}]))), Step { label: "split 等 2 步".into(), op: Some("split".into()), count: 2 });
    }

    #[test]
    fn go_back_and_forth() {
        let t = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::new(t.path().join("P"), t.path().join("T")));
        let id = store.create(Some("测试"), crate::new_project).unwrap().id;
        let emit: crate::Emit = Arc::new(|_: &str, _: Value| {});
        let s = Sessions::new(store, emit, yunxin_engine::Config::default());
        let ops = |v: Value| -> Vec<yunxin_core::Op> { serde_json::from_value(v).unwrap() };
        s.open(&id).unwrap();
        s.apply(&id, &ops(json!([{"op": "add_track", "kind": "audio"}])), By::Ui).unwrap();
        s.apply(&id, &ops(json!([{"op": "set_project", "path": "/name", "value": "二"}])), By::Ui).unwrap();
        s.apply(&id, &ops(json!([{"op": "add_marker", "at": 0}, {"op": "add_marker", "at": 1000}, {"op": "add_marker", "at": 2000}])), By::Ui).unwrap();
        let l = list(&s, &id).unwrap();
        assert_eq!(l.at, 3);
        let names: Vec<_> = l.steps.iter().map(|x| (x.op.clone().unwrap_or_default(), x.count)).collect();
        assert_eq!(names, [("add_track".to_string(), 1), ("set_project".into(), 1), ("add_marker".into(), 3)]);

        let c = go(&s, &id, 1).unwrap();
        assert_eq!((c.project.name.as_str(), c.project.tracks.len(), c.project.markers.len()), ("测试", 2, 0));
        assert!(c.can_redo && matches!(c.by, By::Undo));
        let l = list(&s, &id).unwrap();
        assert_eq!((l.at, l.steps.len()), (1, 3), "撤销的步还在列表里（能重做回来）");
        assert_eq!(l.steps[2].op.as_deref(), Some("add_marker"), "从早到晚的顺序不变");

        let c = go(&s, &id, 3).unwrap();
        assert_eq!((c.project.name.as_str(), c.project.markers.len()), ("二", 3));
        assert!(!c.can_redo && matches!(c.by, By::Redo));
        assert!(go(&s, &id, 4).is_err());
        let c = go(&s, &id, 0).unwrap();
        assert_eq!((c.project.tracks.len(), c.can_undo), (1, false));
    }
}
