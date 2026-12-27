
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
