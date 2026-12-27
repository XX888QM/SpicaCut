
use crate::beat::text;
use crate::session::{oops, relative, Reply, Session};
use serde_json::{json, Value};
use std::path::Path;
use yunxin_core::{secs, Clip, Id, Op, Result, Source, TrackKind, Us, SECOND};
use yunxin_templates::{FillIn, MediaIn};

const TEXT_LEN: f64 = 4.0;

fn text_group(g: &str) -> &str {
    match g {
        "title" => "标题",
        "lower" => "底部条",
        "sale" => "促销",
        "mark" => "强调",
        "act" => "互动",
        g => g,
    }
}

fn film_group(g: &str) -> &str {
    yunxin_templates::GROUPS.iter().find(|x| x.0 == g).map_or(g, |x| x.1)
}

impl Session {
    pub fn template_list(&self, input: &Value) -> Result<Reply> {
        let kind = text(input, "kind");
        if let Some(k) = kind.filter(|k| !["template", "text", "make"].contains(k)) {
            return Err(oops(format!("kind 是 template（30 套模板）/ text（文字模板）/ make（一键成片），不认识 {k}")));
        }
        let want = |k: &str| kind.is_none_or(|x| x == k);
        let built = yunxin_templates::templates();
        let mut out = Vec::new();
        for spec in yunxin_templates::template_specs() {
            let k = if spec.make.is_some() { "make" } else { "template" };
            if !want(k) {
                continue;
            }
            let category = match built.iter().find(|t| t.id == spec.id) {
                Some(t) => film_group(&t.group).to_string(),
                None => "一键成片".into(),
            };
            let mut v = serde_json::to_value(&spec).unwrap_or_default();
            v["kind"] = json!(k);
            v["category"] = json!(category);
            out.push(v);
        }
        if want("text") {
            for t in yunxin_templates::text_templates() {
                let fields: Vec<Value> = t.fields.iter().map(|f| json!({ "id": f.id, "name": f.label, "default": f.default, "maxLen": f.max_len })).collect();
                out.push(json!({
                    "id": format!("{}{}", yunxin_templates::textclip::PREFIX, t.id), "name": t.name, "kind": "text", "category": text_group(&t.group),
                    "slots": [], "fields": fields, "themes": [{ "name": "默认", "color": t.vars.get("accent") }], "vars": t.var_labels, "secs": TEXT_LEN,
                }));
            }
        }
        let mut lines = vec![format!("{} 个模板（套用：yunxin.template-apply {{template, fill: {{media, texts, theme}}}}；一键成片的用 yunxin.make-film）", out.len())];
        lines.extend(out.iter().map(|v| {
            let fields: Vec<&str> = v["fields"].as_array().into_iter().flatten().filter_map(|f| f["id"].as_str()).collect();
            let slots = v["slots"].as_array().map_or(0, Vec::len);
            format!("{} {}（{}）{}{}", v["id"].as_str().unwrap_or(""), v["name"].as_str().unwrap_or(""), v["category"].as_str().unwrap_or(""), if slots > 0 { format!("：{slots} 段照片视频") } else { String::new() }, if fields.is_empty() { String::new() } else { format!("，能改的字 {}", fields.join(" ")) })
        }));
        Ok(Reply::new(lines, json!({ "templates": out })))
    }

    pub fn template_apply(&mut self, input: &Value) -> Result<Reply> {
        let id = text(input, "template").ok_or_else(|| oops("template 要填模板编号（先用 yunxin.template-list 看有哪些）"))?;
        if id.starts_with("make:") {
            return Err(oops("一键成片的模板（make:…）用 yunxin.make-film 做"));
        }
        let (is_text, name, fields, themes, vars, group) = match id.strip_prefix(yunxin_templates::textclip::PREFIX) {
            Some(tid) => {
                let t = yunxin_templates::text_templates().into_iter().find(|t| t.id == tid).ok_or_else(|| oops(format!("没有这个文字模板：{id}（用 yunxin.template-list 看有哪些）")))?;
                let vars: Vec<String> = t.vars.keys().cloned().collect();
                (true, t.name, t.fields, vec!["默认".to_string()], vars, t.group)
            }
            None => {
                let t = yunxin_templates::templates().into_iter().find(|t| t.id == id).ok_or_else(|| oops(format!("没有这个模板：{id}（用 yunxin.template-list 看有哪些）")))?;
                let vars: Vec<String> = t.themes.iter().flat_map(|th| th.vars.keys().cloned()).collect();
                (false, t.name, t.fields, t.themes.iter().map(|th| th.name.clone()).collect::<Vec<_>>(), vars, t.group)
            }
        };
        let mut fill = FillIn::default();
        if let Some(f) = input.get("fill").filter(|f| !f.is_null()) {
            let f = f.as_object().ok_or_else(|| oops("fill 要写成 {media, texts, theme, vars}"))?;
            for (k, v) in f {
                match k.as_str() {
                    "media" => fill.media = self.media_in(v)?,
                    "texts" => {
                        for (fid, s) in v.as_object().ok_or_else(|| oops("fill.texts 要写成 {字段 id: 字}"))? {
                            if !fields.iter().any(|x| &x.id == fid) {
                                let ok: Vec<String> = fields.iter().map(|x| format!("{}（{}）", x.id, x.label)).collect();
                                return Err(oops(format!("「{name}」没有 {fid} 这处字，能改的：{}", ok.join("、"))));
                            }
                            fill.texts.insert(fid.clone(), s.as_str().ok_or_else(|| oops(format!("fill.texts.{fid} 要写字")))?.into());
                        }
                    }
                    "theme" => fill.theme = theme_of(v, &themes)?,
                    "vars" => {
                        for (vk, s) in v.as_object().ok_or_else(|| oops("fill.vars 要写成 {变量: 值}"))? {
                            if !vars.contains(vk) {
                                return Err(oops(format!("「{name}」没有 {vk} 这个变量，能改的：{}", vars.join("、"))));
                            }
                            fill.vars.insert(vk.clone(), s.as_str().ok_or_else(|| oops(format!("fill.vars.{vk} 要写成字（颜色写 #RRGGBB）")))?.into());
                        }
                    }
                    other => return Err(oops(format!("fill 里没有「{other}」这一项，能填 media（照片视频）、texts（改字）、theme（第几套配色）、vars（颜色字体）"))),
                }
            }
        }
        if let Some(v) = input.get("theme").filter(|v| !v.is_null()) {
            fill.theme = theme_of(v, &themes)?;
        }
        let fill_v = serde_json::to_value(&fill).unwrap_or_default();
        let params = match (is_text, fill == FillIn::default()) {
            (true, true) => json!({ "secs": TEXT_LEN }),
            (true, false) => json!({ "secs": TEXT_LEN, "fill": fill_v }),
            (false, true) => json!({}),
            (false, false) => json!({ "fill": fill_v }),
        };
        let (_, inst) = yunxin_templates::source::resolve(id, &params).map_err(oops)?;
        let len = inst.duration;
        let p = self.project();
        let at = match input.get("at").filter(|v| !v.is_null()) {
            Some(v) => secs(v.as_f64().filter(|x| *x >= 0.0).ok_or_else(|| oops("at 是放在片子第几秒"))?),
            None if is_text => 0,
            None => p.tracks.iter().filter(|t| t.main).flat_map(|t| &t.clips).map(Clip::end).max().unwrap_or(0),
        };
        let mut clip = Clip { name: name.clone(), ..Clip::new(Id::default(), Source::Template { template: id.into(), params, duration: Some(len) }, at, 0, len) };
        if is_text {
            let spot = match text_group(&group) {
                "标题" => -0.3,
                "底部条" => 0.22,
                _ => 0.0,
            };
            clip.visual.transform.y = (spot * p.stage.height as f64).round();
        }
        let free = |kind: TrackKind| p.tracks.iter().find(|t| t.kind == kind && !t.main && !t.locked && t.clips.iter().all(|c| c.end() <= at || c.start >= at + len)).map(|t| t.id.clone());
        let mut ops = Vec::new();
        let track = match text(input, "track") {
            Some(t) => {
                let tr = p.tracks.iter().find(|x| x.id.as_str() == t).ok_or_else(|| oops(format!("没有轨道 {t}")))?;
                if !tr.kind.accepts(&clip.source) {
                    return Err(oops(format!("{}轨上放不了模板，换视频轨或文字轨", tr.kind.label())));
                }
                ops.push(Op::AddClip { track: tr.id.clone(), clip });
                tr.id.clone()
            }
            None => {
                let main = p.tracks.iter().find(|t| t.main && !t.locked).map(|t| t.id.clone());
                match (is_text, main) {
                    (false, Some(m)) => {
                        ops.push(Op::InsertClip { track: m.clone(), at, clip });
                        m
                    }
                    _ => {
                        let kind = if is_text { TrackKind::Text } else { TrackKind::Video };
                        let tid = match free(kind) {
                            Some(t) => t,
                            None => {
                                let mut n = p.next_id + 1;
                                while p.id_taken(&format!("tpl{n}")) {
                                    n += 1;
                                }
                                let id = Id(format!("tpl{n}"));
                                ops.push(Op::AddTrack { kind, at: None, name: String::new(), id: Some(id.clone()) });
                                id
                            }
                        };
                        ops.push(Op::AddClip { track: tid.clone(), clip });
                        tid
                    }
                }
            }
        };
        let made = self.apply(&ops, &format!("套模板「{name}」"))?;
        let cid = made.last().cloned().unwrap_or_default();
        let at = yunxin_core::query::find_clip(self.project(), &cid).map_or(at, |(_, c)| c.start);
        Ok(Reply::new(
            vec![format!("套好了「{name}」：{} 秒，放在第 {:.1} 秒", fmt(len), yunxin_core::to_secs(at))],
            json!({ "clip": cid, "track": track, "at": yunxin_core::to_secs(at), "length": yunxin_core::to_secs(len) }),
        ))
    }

    fn media_in(&self, v: &Value) -> Result<Vec<MediaIn>> {
        let list = v.as_array().ok_or_else(|| oops("fill.media 要写成照片视频的路径列表"))?;
        list.iter()
            .map(|m| {
                let path = match m {
                    Value::String(s) => s.clone(),
                    Value::Object(o) => {
                        if let Some(k) = o.keys().find(|k| !["path", "video", "secs"].contains(&k.as_str())) {
                            return Err(oops(format!("fill.media 每项只认 path、video、secs，不认识 {k}")));
                        }
                        o.get("path").and_then(Value::as_str).ok_or_else(|| oops("fill.media 每项要有 path"))?.to_string()
                    }
                    _ => return Err(oops("fill.media 每项写路径")),
                };
                let full = if Path::new(&path).is_absolute() { path.clone().into() } else { self.abs(&path) };
                if !full.is_file() {
                    return Err(oops(format!("找不到素材：{path}")));
                }
                let rel = if full.starts_with(&self.dir) { relative(&self.dir, &full)? } else { path.clone() };
                let info = yunxin_media::probe(&self.tools()?, &full).map_err(crate::session::media_err)?;
                if info.video.is_none() {
                    return Err(oops(format!("{path} 不是照片或视频")));
                }
                let video = info.kind == yunxin_media::MediaKind::Video;
                Ok(MediaIn { path: rel, video, secs: video.then_some(info.duration) })
            })
            .collect()
    }
}

fn theme_of(v: &Value, names: &[String]) -> Result<usize> {
    let by_name = v.as_str().and_then(|s| names.iter().position(|n| n == s).or_else(|| s.parse().ok()));
    v.as_u64().map(|x| x as usize).or(by_name).filter(|x| *x < names.len()).ok_or_else(|| oops(format!("theme 是第几套配色（从 0 数）或配色名，这个模板有 {} 套：{}", names.len(), names.join("、"))))
}

fn fmt(t: Us) -> String {
    format!("{:.1}", t as f64 / SECOND as f64)
}
