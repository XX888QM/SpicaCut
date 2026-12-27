
use crate::out::ExportSpec;
use crate::session::{oops, Reply, Session};
use serde_json::{json, Value};
use yunxin_core::{secs, Id, Op, Project, Reporter, Result};

pub const NAMES: [&str; 8] = ["timeline-new", "timeline-copy", "timeline-rename", "timeline-delete", "timeline-switch", "timeline-move", "timeline-nest", "timeline-export"];

fn list(p: &Project) -> Value {
    if p.timelines.is_empty() {
        return json!([{ "id": null, "name": "时间线01", "active": true }]);
    }
    p.timelines.iter().map(|t| json!({ "id": t.id, "name": t.name, "active": t.body.is_none() })).collect()
}

fn find(p: &Project, v: Option<&Value>) -> Result<Option<Id>> {
    let Some(s) = v.and_then(Value::as_str).filter(|s| !s.trim().is_empty()) else { return Ok(None) };
    p.timelines
        .iter()
        .find(|t| t.id.0 == s)
        .or_else(|| p.timelines.iter().find(|t| t.name == s.trim()))
        .map(|t| Some(t.id.clone()))
        .ok_or_else(|| {
            let have: Vec<String> = p.timelines.iter().map(|t| format!("{}「{}」", t.id, t.name)).collect();
            oops(if have.is_empty() { format!("找不到时间线「{s}」：这个草稿只有一条") } else { format!("找不到时间线「{s}」，有的是：{}", have.join("、")) })
        })
}

fn need(p: &Project, v: Option<&Value>) -> Result<Id> {
    find(p, v)?.ok_or_else(|| oops("timeline 要填时间线的 id 或名字"))
}

fn name_of(p: &Project, id: &Id) -> String {
    p.timelines.iter().find(|t| &t.id == id).map(|t| t.name.clone()).unwrap_or_default()
}

fn active_name(p: &Project) -> String {
    p.active_timeline().map_or_else(|| "时间线01".into(), |i| p.timelines[i].name.clone())
}

impl Session {
    pub(crate) fn timeline_action(&mut self, name: &str, input: &Value, r: &Reporter) -> Result<Reply> {
        let text = |k: &str| input.get(k).and_then(Value::as_str).map(String::from);
        let p = self.project();
        let (op, label) = match name {
            "timeline-new" => (Op::AddTimeline { name: text("name"), id: None }, "新建时间线"),
            "timeline-copy" => (Op::DuplicateTimeline { timeline: find(p, input.get("timeline"))?, name: text("name"), id: None }, "复制时间线"),
            "timeline-rename" => (Op::RenameTimeline { timeline: find(p, input.get("timeline"))?, name: text("name").unwrap_or_default() }, "时间线改名"),
            "timeline-delete" => (Op::RemoveTimeline { timeline: need(p, input.get("timeline"))? }, "删除时间线"),
            "timeline-switch" => (Op::SwitchTimeline { timeline: need(p, input.get("timeline"))? }, "切换时间线"),
            "timeline-move" => (Op::MoveTimeline { timeline: need(p, input.get("timeline"))?, to: input.get("to").and_then(Value::as_u64).unwrap_or(0) as usize }, "调时间线顺序"),
            "timeline-nest" => {
                let timeline = need(p, input.get("timeline"))?;
                let track = text("track").map(Id::from);
                let on = track.as_ref().and_then(|t| p.tracks.iter().find(|x| &x.id == t)).or_else(|| p.tracks.iter().find(|t| t.main));
                let at = input.get("at").and_then(Value::as_f64).map_or_else(|| on.and_then(|t| t.clips.iter().map(|c| c.end()).max()).unwrap_or(0), secs);
                (Op::NestTimeline { timeline, track, at, id: None }, "放进时间线")
            }
            "timeline-export" => return self.export_timeline(input, r),
            other => return Err(oops(format!("没有这个功能：{other}"))),
        };
        let created = self.apply(&[op], label)?;
        let p = self.project();
        let line = match name {
            "timeline-new" | "timeline-copy" => format!("{label}「{}」，现在在这条上", active_name(p)),
            "timeline-switch" => format!("切到了「{}」：改的、导出的都是这条", active_name(p)),
            "timeline-delete" => format!("删好了，现在在「{}」上（用到的素材都还在）", active_name(p)),
            "timeline-nest" => format!("放好了：片段 {}（放的是「{}」，那条改了这里跟着变）", created.last().map(|i| i.0.as_str()).unwrap_or(""), name_of(p, &need(p, input.get("timeline"))?)),
            _ => format!("{label}好了"),
        };
        let names: Vec<String> = p.timelines.iter().map(|t| if t.body.is_none() { format!("「{}」（眼前）", t.name) } else { format!("「{}」", t.name) }).collect();
        Ok(Reply::new(vec![line, format!("时间线：{}", names.join("、"))], json!({ "timelines": list(p), "created": created })))
    }

    fn export_timeline(&self, input: &Value, r: &Reporter) -> Result<Reply> {
        let p = self.project();
        let id = need(p, input.get("timeline"))?;
        let num = |k: &str| input.get(k).and_then(Value::as_f64);
        let range = (num("from").is_some() || num("to").is_some()).then(|| (secs(num("from").unwrap_or(0.0)), num("to").map_or(i64::MAX, secs)));
        let spec = ExportSpec { fps: num("fps").map(|f| f.round() as u32), uhd: input.get("uhd") == Some(&Value::Bool(true)), range, ..Default::default() };
        let mut view = p.timeline_project(&id)?;
        if p.active_timeline().is_some_and(|i| p.timelines[i].id != id) {
            view.name = format!("{}-{}", if p.name.is_empty() { "成片" } else { &p.name }, name_of(p, &id));
        }
        let mut got = self.export_of(&view, &spec, r)?;
        got.lines.insert(0, format!("导出的是时间线「{}」", name_of(p, &id)));
        Ok(got)
    }
}
