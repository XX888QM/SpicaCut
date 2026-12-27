
use crate::error::{Error, Result};
use crate::keyframe::{Ease, Prop};
use crate::model::{Clip, Crop, Id, Project, Source, Speed, Track, TrackKind, WordTime};
use crate::time::Us;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Start,
    End,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CueInput {
    pub start: Us,
    pub end: Us,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<WordTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    AddTrack {
        kind: TrackKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<usize>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    RemoveTrack { track: Id },
    MoveTrack { track: Id, to: usize },
    SetTrack { track: Id, path: String, value: serde_json::Value },

    AddClip { track: Id, clip: Clip },
    InsertClip { track: Id, at: Us, clip: Clip },
    OverwriteClip { track: Id, at: Us, clip: Clip },

    Split { clip: Id, at: Us },
    Delete {
        clips: Vec<Id>,
        #[serde(default)]
        ripple: bool,
    },
    Trim {
        clip: Id,
        edge: Edge,
        to: Us,
        #[serde(default)]
        ripple: bool,
    },
    Slip { clip: Id, by: Us },
    Move {
        clip: Id,
        start: Us,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<Id>,
    },
    SetSpeed {
        clip: Id,
        speed: Speed,
        #[serde(default)]
        ripple: bool,
    },

    CutRange { start: Us, end: Us },

    Set { clip: Id, path: String, value: serde_json::Value },
    SetKeyframe {
        clip: Id,
        prop: Prop,
        at: Us,
        value: f64,
        #[serde(default)]
        ease: Ease,
    },
    RemoveKeyframe { clip: Id, prop: Prop, at: Us },
    AddTransition { clip: Id, kind: String, duration: Us },
    RemoveTransition { clip: Id },
    Freeze {
        clip: Id,
        at: Us,
        #[serde(default = "three_secs")]
        duration: Us,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    Reverse { clip: Id },
    Mirror {
        clip: Id,
        #[serde(default)]
        vertical: bool,
    },
    Rotate { clip: Id, degrees: f64 },
    Crop { clip: Id, crop: Crop },
    ReplaceSource { clip: Id, source: Source },

    AddCue {
        track: Id,
        cue: CueInput,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    EditCue {
        clip: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<Vec<WordTime>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second: Option<String>,
    },
    SetCues { track: Id, cues: Vec<CueInput> },

    Link { clips: Vec<Id> },
    Unlink { clips: Vec<Id> },
    MakeCompound {
        clips: Vec<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    BreakCompound { clip: Id },
    OpenCompound {
        clip: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },

    Duplicate { clips: Vec<Id> },
    Paste { track: Id, at: Us, clips: Vec<Clip> },
    DetachAudio {
        clip: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },

    SetProject { path: String, value: serde_json::Value },
    AddMarker {
        at: Us,
        #[serde(default)]
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    RemoveMarker { marker: Id },
    RenameMarker { marker: Id, label: String },
    SetMarker {
        marker: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<Us>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<crate::model::Color>,
    },

    AddTimeline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    DuplicateTimeline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },
    RenameTimeline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<Id>,
        name: String,
    },
    RemoveTimeline { timeline: Id },
    SwitchTimeline { timeline: Id },
    MoveTimeline { timeline: Id, to: usize },
    NestTimeline {
        timeline: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        track: Option<Id>,
        at: Us,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<Id>,
    },

    Patch(Patch),
}

impl Serialize for Op {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        Op::serialize(self, s)
    }
}

impl<'de> Deserialize<'de> for Op {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Op, D::Error> {
        let mut v = Value::deserialize(d)?;
        let depth = crate::io::value_depth(&v, 0).map_err(serde::de::Error::custom)?;
        crate::io::with_stack(depth, || {
            let name = v.get("op").and_then(Value::as_str).unwrap_or("").to_owned();
            let op = Op::deserialize(&v).map_err(|e| Error::invalid(plain_error(&name, &e.to_string())))?;
            match &op {
                Op::AddClip { clip, .. } | Op::InsertClip { clip, .. } | Op::OverwriteClip { clip, .. } => {
                    strip_snapshot_length(&mut v["clip"], clip)?;
                    check_input(&v["clip"], clip, "")
                }
                Op::Paste { clips, .. } => {
                    for (i, clip) in clips.iter().enumerate() {
                        strip_snapshot_length(&mut v["clips"][i], clip)?;
                    }
                    check_items(&v["clips"], clips)
                }
                Op::AddCue { cue, .. } => check_input(&v["cue"], cue, ""),
                Op::EditCue { words: Some(words), .. } => check_items(&v["words"], words),
                Op::SetCues { cues, .. } => check_items(&v["cues"], cues),
                Op::ReplaceSource { source, .. } => check_input(&v["source"], source, ""),
                Op::Crop { crop, .. } => check_input(&v["crop"], crop, ""),
                _ => Ok(()),
            }.map_err(|e| e.context(format!("{name} ")))?;
            Ok(op)
        }).map_err(serde::de::Error::custom)
    }
}

fn strip_snapshot_length(raw: &mut Value, clip: &Clip) -> Result<()> {
    let obj = raw.as_object_mut().ok_or_else(|| Error::invalid("片段要用对象"))?;
    if let Some(len) = obj.remove("len") {
        if len.as_i64() != Some(clip.len()) {
            return Err(Error::invalid(format!("片段 {} 长度不对", clip.id)));
        }
    }
    if let Source::Compound { tracks } = &clip.source {
        let nested = raw.pointer_mut("/source/tracks").and_then(Value::as_array_mut).ok_or_else(|| Error::invalid("复合片段缺少轨道"))?;
        for (track, t) in nested.iter_mut().zip(tracks) {
            let inner = track.get_mut("clips").and_then(Value::as_array_mut);
            for (node, child) in inner.into_iter().flatten().zip(&t.clips) {
                strip_snapshot_length(node, child)?;
            }
        }
    }
    Ok(())
}

fn check_items<T: Serialize + DeserializeOwned>(input: &Value, items: &[T]) -> Result<()> {
    for (i, item) in items.iter().enumerate() {
        check_input(&input[i], item, "").map_err(|e| e.context(format!("第 {} 项", i + 1)))?;
    }
    Ok(())
}

pub(crate) fn check_input<T: Serialize + DeserializeOwned>(input: &Value, parsed: &T, path: &str) -> Result<()> {
    let saved = serde_json::to_value(parsed).map_err(|e| Error::invalid(e.to_string()))?;
    let Some(raw) = input.pointer(path) else { return Err(Error::invalid(format!("没有 {path} 这一项"))) };
    check_keys(raw, saved.pointer(path).unwrap_or(&Value::Null), path, &|ptr| {
        let mut probe = input.clone();
        let Some(slot) = probe.pointer_mut(ptr) else { return false };
        *slot = serde_json::json!([[["~"]]]);
        serde_json::from_value::<T>(probe).is_err()
    })
}

fn check_keys(raw: &Value, saved: &Value, path: &str, known: &impl Fn(&str) -> bool) -> Result<()> {
    match raw {
        Value::Object(m) => {
            for (k, v) in m {
                let field = saved.get(k);
                if field == Some(v) {
                    continue;
                }
                let ptr = format!("{path}/{}", k.replace('~', "~0").replace('/', "~1"));
                if field.is_none() && !known(&ptr) {
                    return Err(Error::invalid(format!("没有 {ptr} 这一项")));
                }
                check_keys(v, field.unwrap_or(&Value::Null), &ptr, known)?;
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                check_keys(v, &saved[i], &format!("{path}/{i}"), known)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn plain_error(op: &str, e: &str) -> String {
    let Some(rest) = e.strip_prefix("unknown field `") else { return e.to_string() };
    let Some((field, expected)) = rest.rsplit_once("`, expected ") else { return e.to_string() };
    let known: Vec<&str> = expected.split('`').skip(1).step_by(2).collect();
    if known.is_empty() {
        return format!("{op} 不带任何字段，多了 {field}");
    }
    let dist = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for j in 0..b.len() {
                let cur = row[j + 1];
                row[j + 1] = (prev + usize::from(ca != b[j])).min(row[j] + 1).min(cur + 1);
                prev = cur;
            }
        }
        row[b.len()]
    };
    let near = known.iter().map(|k| (dist(field, k), *k)).min().filter(|(d, k)| *d <= 2.max(k.chars().count() / 3));
    let guess = near.map_or(String::new(), |(_, k)| format!("，是不是 {k}？"));
    format!("{op} 没有 {field} 这一项{guess}（它认得：{}）", known.join("、"))
}

fn three_secs() -> Us {
    3_000_000
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<Id>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<Box<Project>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timelines: Option<Vec<crate::model::Timeline>>,
}

impl Patch {
    pub fn diff(from: &Project, to: &Project) -> Patch {
        let ids = |p: &Project| p.tracks.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        let tracks = to
            .tracks
            .iter()
            .filter(|t| from.tracks.iter().find(|f| f.id == t.id) != Some(t))
            .cloned()
            .collect();
        let order = (ids(from) != ids(to)).then(|| ids(to));
        let head = (head_of(from) != head_of(to)).then(|| Box::new(head_of(to)));
        let timelines = (from.timelines != to.timelines).then(|| to.timelines.clone());
        Patch { tracks, order, head, timelines }
    }

    pub fn apply_to(&self, p: &mut Project) {
        for t in &self.tracks {
            match p.tracks.iter_mut().find(|x| x.id == t.id) {
                Some(x) => *x = t.clone(),
                None => p.tracks.push(t.clone()),
            }
        }
        if let Some(order) = &self.order {
            let mut old = std::mem::take(&mut p.tracks);
            p.tracks = order.iter().filter_map(|id| old.iter().position(|t| &t.id == id).map(|i| old.swap_remove(i))).collect();
        }
        if let Some(head) = &self.head {
            let (tracks, timelines) = (std::mem::take(&mut p.tracks), std::mem::take(&mut p.timelines));
            *p = Project { tracks, timelines, ..(**head).clone() };
        }
        if let Some(t) = &self.timelines {
            p.timelines = t.clone();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.order.is_none() && self.head.is_none() && self.timelines.is_none()
    }
}

fn head_of(p: &Project) -> Project {
    let Project { version, name, stage, settings, tracks: _, markers, cover, meta, next_id, timelines: _, fonts } = p;
    Project { version: *version, name: name.clone(), stage: stage.clone(), settings: *settings, tracks: Vec::new(), markers: markers.clone(), cover: cover.clone(), meta: meta.clone(), next_id: *next_id, timelines: Vec::new(), fonts: fonts.clone() }
}

#[derive(Clone, Debug)]
pub struct Applied {
    pub project: Project,
    pub inverse: Vec<Op>,
    pub created: Vec<Id>,
}

pub fn apply(project: &Project, ops: &[Op]) -> Result<Applied> {
    let mut next = project.clone();
    let mut created = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        crate::edit::apply_one(&mut next, op, &mut created)
            .and_then(|_| crate::edit::validate(&next))
            .map_err(|e| if ops.len() > 1 { e.context(format!("第 {} 步：", i + 1)) } else { e })?;
    }
    if ops.iter().any(|op| matches!(op, Op::Move { .. } | Op::Trim { .. } | Op::Slip { .. } | Op::Delete { .. } | Op::RemoveTrack { .. }
        | Op::SetSpeed { .. } | Op::Reverse { .. } | Op::InsertClip { .. } | Op::OverwriteClip { .. } | Op::CutRange { .. } | Op::AddClip { .. })) {
        crate::edit::follow_beats(project, &mut next, &created);
    }
    let inverse = vec![Op::Patch(Patch::diff(&next, project))];
    Ok(Applied { project: next, inverse, created })
}
