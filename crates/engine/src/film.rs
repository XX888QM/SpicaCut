
use crate::auto::Brain;
use crate::session::{oops, Reply, Session};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use yunxin_ai::brain::{self as ai, AdCopy, CopyKind, Facts};
use yunxin_core::{fmt_time, secs, to_secs, Clip, Error, ErrorCode, Id, Op, Reporter, Result, Source, Speed, TrackKind, Us};
use yunxin_templates::make::{make_with, sets, Cue, Look, MakeInput, MakeMedia};
use yunxin_templates::source::MakeParams;

const PACK_TRACK: &str = "口播包装";
pub(crate) const VOICE_TRACKS: (&str, &str) = ("一键配音", "一键配音字幕");
pub(crate) const TEXTS: [&str; 20] = ["name", "slogan", "tagline", "price", "priceNote", "note", "cta", "shop", "brand", "phone", "address", "closing", "title", "sub", "was", "now", "deadline", "button", "person", "role"];

fn said(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn listed(v: &Value) -> Vec<String> {
    let all: Vec<String> = match v {
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        Value::String(s) => s.lines().map(String::from).collect(),
        _ => vec![],
    };
    all.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn paths(v: &Value, what: &str) -> Result<Vec<String>> {
    let all: Vec<String> = match v {
        Value::Null => vec![],
        Value::String(s) => s.lines().map(String::from).collect(),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .map(|(i, x)| x.as_str().or_else(|| x["path"].as_str()).map(String::from).ok_or_else(|| oops(format!("{what} 第 {} 项不是文件路径：{x}", i + 1))))
            .collect::<Result<_>>()?,
        x => return Err(oops(format!("{what} 要写文件路径（一个，或者一串），现在是 {x}"))),
    };
    Ok(all.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
}

fn file_name(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

fn cues(v: &Value) -> Vec<Cue> {
    v.as_array().into_iter().flatten().map(|x| Cue { at: x["at"].as_f64().unwrap_or(-1.0), text: said(x, "text"), sub: said(x, "sub") }).collect()
}

fn set_name(set: &str) -> Option<&'static str> {
    sets().into_iter().find(|s| s.id == set).map(|s| s.name)
}

fn tag(set: &str) -> String {
    format!("make:{set}")
}

fn params_of(make: MakeParams, look: Look) -> Value {
    let mut p = json!({ "make": make });
    if look.captions {
        p["captions"] = json!(true);
    }
    if look.wide {
        p["wide"] = json!(true);
    }
    p
}

pub(crate) fn band_y(stage_h: u32) -> f64 {
    let (a, b) = yunxin_templates::instance::CAPTION_BAND;
    ((a + b) as f64 / 2.0 - 0.5) * stage_h as f64
}

fn is_ours(c: &Clip, tag: &str) -> bool {
    matches!(&c.source, Source::Template { template, .. } if template == tag)
}

impl Session {
    fn make_media(&self, rel: &str) -> Result<MakeMedia> {
        if rel.trim().is_empty() || !self.abs(rel).is_file() {
            return Err(oops(format!("找不到这个素材：{rel}")));
        }
        let m = self.probe(rel)?;
        let video = match m.kind {
            yunxin_media::MediaKind::Video => true,
            yunxin_media::MediaKind::Image => false,
            yunxin_media::MediaKind::Audio => return Err(oops(format!("“{}”不是照片也不是视频", rel.rsplit('/').next().unwrap_or(rel)))),
        };
        let (width, height) = m.video.as_ref().map_or((0, 0), |v| v.display_size());
        Ok(MakeMedia { path: rel.into(), video, secs: if video { m.duration } else { 0.0 }, width, height })
    }

    fn make_input(&self, v: &Value) -> Result<MakeInput> {
        let texts: BTreeMap<String, String> = TEXTS.iter().map(|k| (k.to_string(), said(v, k))).filter(|(_, x)| !x.is_empty()).collect();
        let photos = paths(&v["photos"], "photos")?.iter().map(|p| self.make_media(p)).collect::<Result<Vec<_>>>()?;
        let logo = match said(v, "logo") {
            l if l.is_empty() => None,
            l => Some(self.make_media(&l)?),
        };
        Ok(MakeInput {
            texts,
            photos,
            logo,
            points: listed(&v["points"]),
            offers: listed(&v["offers"]),
            keywords: cues(&v["keywords"]),
            chapters: cues(&v["chapters"]),
            bar: v["bar"].as_bool(),
            end: v["end"].as_bool(),
            ..Default::default()
        })
    }

    pub fn make_film(&mut self, v: &Value) -> Result<Reply> {
        let set = said(v, "template");
        let name = set_name(&set).ok_or_else(|| oops("template 要填 product（产品介绍）、car（车辆介绍）、promo（活动促销）或 talk（口播包装）"))?;
        let theme = said(v, "theme");
        let mut input = self.make_input(v)?;
        if set == "talk" {
            let only = said(v, "clip");
            return self.pack_talk(input, &theme, (!only.is_empty()).then_some(only.as_str()));
        }
        let p = self.project();
        let tag = tag(&set);
        let pictures: Vec<(usize, &Clip)> = p.tracks.iter().enumerate().filter(|(_, t)| t.kind.is_visual() && t.kind != TrackKind::Caption).flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c))).collect();
        let last = pictures.iter().filter(|(_, c)| is_ours(c, &tag)).max_by_key(|(_, c)| c.start).map(|x| x.1);
        let run: Vec<(usize, &Clip)> = pictures.iter().filter(|(_, c)| last.is_some_and(|l| l.source == c.source)).copied().collect();
        let mode = match said(v, "mode").as_str() {
            "" if pictures.is_empty() => "append".to_string(),
            "" if !run.is_empty() && run.len() == pictures.len() => "again".to_string(),
            "" => {
                return Ok(Reply::new(
                    vec!["片子里已经有画面了：要接在片尾（mode: append）、换掉已有的画面（replace），还是只换掉上次生成的（again）？".into()],
                    json!({ "ask": true, "again": last.is_some() }),
                ))
            }
            m => m.to_string(),
        };
        let main = yunxin_core::main_index(p).ok_or_else(|| oops("草稿里没有主轨"))?;
        let mut ops = Vec::new();
        let mut gone = String::new();
        let (track, from) = match mode.as_str() {
            "again" => {
                let (ti, first) = run.iter().min_by_key(|(_, c)| c.start).copied().ok_or_else(|| oops(format!("片子里没有之前生成的“{name}”")))?;
                if run.iter().any(|(ti, _)| p.tracks[*ti].locked) {
                    return Err(oops("上次生成的在锁住的轨道上，先解锁"));
                }
                ops.push(Op::Delete { clips: run.iter().map(|x| x.1.id.clone()).collect(), ripple: true });
                (p.tracks[ti].id.clone(), first.start)
            }
            "replace" => {
                let out: Vec<Id> = pictures.iter().filter(|(ti, _)| !p.tracks[*ti].locked).map(|(_, c)| c.id.clone()).collect();
                if !out.is_empty() {
                    gone = format!("。换掉了原来的 {} 段画面（跟画面编组的声音一起），字幕、别的声音留着", out.len());
                    ops.push(Op::Delete { clips: out, ripple: false });
                }
                (p.tracks[main].id.clone(), 0)
            }
            "append" => (p.tracks[main].id.clone(), p.tracks[main].clips.iter().map(|c| c.end()).max().unwrap_or(0)),
            m => return Err(oops(format!("mode 是 append（接在片尾）、replace（换掉已有的）或 again（换掉上次生成的），不认识 {m}"))),
        };
        let fresh = pictures.is_empty() || mode == "replace";
        let mut wide = p.stage.width > p.stage.height;
        match said(v, "shape").as_str() {
            "" => {}
            "landscape" | "portrait" if fresh => {
                wide = said(v, "shape") == "landscape";
                let (w, h) = if wide { (1920, 1080) } else { (1080, 1920) };
                ops.push(Op::SetProject { path: "/stage/width".into(), value: w.into() });
                ops.push(Op::SetProject { path: "/stage/height".into(), value: h.into() });
            }
            "landscape" | "portrait" => {}
            x => return Err(oops(format!("shape 是 landscape（横屏）或 portrait（竖屏），不认识 {x}"))),
        }
        let captions = v["captions"].as_bool().unwrap_or_else(|| p.tracks.iter().any(|t| t.kind == TrackKind::Caption && !t.hidden));
        let look = Look { wide, captions };
        let most = if set == "promo" { 4 } else { 9 };
        let unused: Vec<String> = input.photos.iter().skip(most).map(|m| m.path.clone()).collect();
        input.photos.truncate(most);
        let used: Vec<String> = input.photos.iter().map(|m| m.path.clone()).collect();
        let made = make_with(&set, &theme, &input, look).map_err(oops)?;
        let len = secs(made.template.beats);
        if len <= 0 {
            return Err(oops("排出来是空的"));
        }
        let params = params_of(MakeParams { set: set.clone(), theme, input }, look);
        let mut clip = Clip::new(Id::default(), Source::Template { template: tag.clone(), params, duration: Some(len) }, from, 0, len);
        clip.name = name.into();
        ops.push(Op::InsertClip { track, at: from, clip });
        let notes = vec![String::new(); ops.len() - 1].into_iter().chain([format!("{name}，{} 个镜头", made.shots.len())]).collect::<Vec<_>>();
        let ids = self.apply_noted(&ops, &notes, name)?;
        let id = ids.last().cloned().unwrap_or_default();
        let start = yunxin_core::query::find_clip(self.project(), &id).map_or(from, |(_, c)| c.start);
        let missing = if made.missing.is_empty() { String::new() } else { format!("。{}", made.missing.join("；")) };
        let mut lines = vec![format!(
            "{name}做好了，{} 个镜头，共 {:.1} 秒{}{missing}{gone}",
            made.shots.len(),
            to_secs(len),
            if start > 0 { format!("（从第 {:.1} 秒开始）", to_secs(start)) } else { String::new() }
        )];
        let names = used.iter().map(|p| file_name(p)).collect::<Vec<_>>().join("、");
        lines.push(match used.len() {
            0 => "没选照片/视频，画面只有字".to_string(),
            1 if set != "promo" => format!("用了 1 个照片/视频（{names}），只做开场；多选几个，后面每个一个镜头"),
            n => format!("用了 {n} 个照片/视频：{names}"),
        });
        if !unused.is_empty() {
            lines.push(format!("一条最多放 {most} 个，这几个没用上：{}", unused.iter().map(|p| file_name(p)).collect::<Vec<_>>().join("、")));
        }
        Ok(Reply::new(lines, json!({ "clip": id, "mark": tag, "mode": mode, "from": to_secs(start), "seconds": to_secs(len), "shots": made.shots, "missing": made.missing, "photos": used, "unused": unused, "wide": wide, "captions": captions })))
    }

    pub fn pack_talk(&mut self, mut input: MakeInput, theme: &str, only: Option<&str>) -> Result<Reply> {
        let p = self.project();
        let tag = tag("talk");
        let own: Vec<(usize, &Clip)> = p.tracks.iter().enumerate().filter(|(_, t)| !t.hidden).flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c))).filter(|(_, c)| !c.disabled && !is_ours(c, &tag)).collect();
        if let Some(id) = only {
            if !own.iter().any(|(_, c)| c.id.as_str() == id && matches!(c.source, Source::Video { .. })) {
                return Err(oops("选中的不是视频片段"));
            }
        }
        let videos: Vec<&Clip> = own.iter().map(|x| x.1).filter(|c| matches!(c.source, Source::Video { .. }) && only.is_none_or(|id| c.id.as_str() == id)).collect();
        let (Some(from), Some(to)) = (videos.iter().map(|c| c.start).min(), videos.iter().map(|c| c.end()).max()) else {
            return Err(oops("片子里还没有视频：先把口播视频放到时间线上"));
        };
        let tail = own.iter().filter(|(ti, _)| p.tracks[*ti].kind.is_visual() && p.tracks[*ti].kind != TrackKind::Caption).map(|(_, c)| c.end()).max().unwrap_or(to);
        (input.from, input.to, input.tail) = (to_secs(from), to_secs(to), Some(to_secs(tail)));
        let look = Look { wide: p.stage.width > p.stage.height, captions: false };
        let made = make_with("talk", theme, &input, look).map_err(oops)?;
        let olds: Vec<(usize, &Clip)> = p.tracks.iter().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c))).filter(|(_, c)| is_ours(c, &tag)).collect();
        if olds.iter().any(|(ti, _)| p.tracks[*ti].locked) {
            return Err(oops("上次的口播包装在锁住的轨道上，先解锁"));
        }
        let mut ops = Vec::new();
        if !olds.is_empty() {
            ops.push(Op::Delete { clips: olds.iter().map(|x| x.1.id.clone()).collect(), ripple: false });
        }
        let len = secs(made.template.beats);
        let track = match p.tracks.iter().find(|t| t.kind == TrackKind::Text && t.name == PACK_TRACK && !t.locked && t.clips.iter().all(|c| is_ours(c, &tag))) {
            Some(t) => t.id.clone(),
            None => {
                let id = Id((1..).map(|k| format!("pack{k}")).find(|x| !p.id_taken(x)).unwrap_or_default());
                let at = p.tracks.iter().position(|t| t.kind == TrackKind::Caption);
                ops.push(Op::AddTrack { kind: TrackKind::Text, at, name: PACK_TRACK.into(), id: Some(id.clone()) });
                id
            }
        };
        let has_brand = input.texts.get("brand").is_some_and(|b| !b.is_empty()) || input.logo.is_some();
        let params = params_of(MakeParams { set: "talk".into(), theme: theme.into(), input: input.clone() }, look);
        let mut clip = Clip::new(Id::default(), Source::Template { template: tag.clone(), params, duration: Some(len) }, secs(made.start), 0, len);
        clip.name = "口播包装".into();
        ops.push(Op::AddClip { track, clip });
        let notes: Vec<String> = ops.iter().map(|_| "口播包装".to_string()).collect();
        let again = !olds.is_empty();
        let ids = self.apply_noted(&ops, &notes, "口播包装")?;
        let shown: Vec<&str> = made.shots.iter().map(|s| s.trim_start_matches("口播-")).collect();
        let mut line = format!("口播包装{}加好了：{}", if again { "重新" } else { "" }, shown.join("、"));
        if input.end != Some(false) && !has_brand {
            line.push_str("。没填店名，没放关注页");
        }
        Ok(Reply::new(vec![line], json!({ "clip": ids.last(), "from": to_secs(from), "to": to_secs(to), "shots": made.shots, "again": again })))
    }

    pub(crate) fn one_click_ad(&mut self, o: &crate::auto::OneClick, brain: Option<&dyn Brain>, r: &Reporter) -> Result<Reply> {
        let promo = o.kind == "promo";
        let (kind, set) = if promo { (CopyKind::Promo, "promo") } else { (CopyKind::Product, "product") };
        let f = &o.fields;
        let step = |n: u64, what: &str| -> Result<()> {
            r.check()?;
            r.report("一键成片", n, 5, what);
            Ok(())
        };
        let mut notes: Vec<String> = Vec::new();

        step(0, "看素材")?;
        let need = if promo { ("title", "活动标题") } else { ("name", "产品名") };
        if said(f, need.0).is_empty() {
            return Err(oops(format!("还没填{}", need.1)));
        }
        let most = if promo { 4 } else { 9 };
        let files: Vec<String> = o.files.iter().take(most).cloned().collect();
        if o.files.len() > most {
            notes.push(format!("一条片子最多放 {most} 个素材，用了前 {most} 个，还有 {} 个没用上", o.files.len() - most));
        }
        for file in &files {
            self.make_media(file)?;
        }

        step(1, if promo { "写配音稿" } else { "写文案" })?;
        let facts: Facts = serde_json::from_value(f.clone()).unwrap_or_default();
        let voice_off = f.get("voice") == Some(&Value::Bool(false));
        let plain = ai::plain_copy(kind, &facts);
        let copy: AdCopy = if promo && voice_off {
            plain
        } else if let Some(a) = o.answer.as_deref() {
            let v: Value = serde_json::from_str(a.trim()).map_err(|e| oops(format!("answer 不是 JSON：{e}")))?;
            let c = ai::read_copy(kind, &v, &facts).map_err(|e| oops(format!("answer 不对：{e}")))?;
            notes.push(format!("这是 AI 写的，发之前看看有没有不对的：{}", c.voice));
            c
        } else if let Some(b) = brain {
            match b.copy(kind, &facts, files.len()) {
                Ok(c) => {
                    notes.push(format!("这是 AI 写的，发之前看看有没有不对的：{}", c.voice));
                    c
                }
                Err(e) => {
                    notes.push(format!("AI 没写成（{e}），用了你填的原话"));
                    plain
                }
            }
        } else if o.ask {
            return Ok(Reply::new(vec![format!("这一步要你来写：{}的文案（只回 JSON）", if promo { "活动促销" } else { "产品介绍" })], json!({ "ask": { "prompt": ai::copy_prompt(kind, &facts, files.len()), "inputs": [] } })));
        } else {
            plain
        };
        if !copy.dropped.is_empty() {
            notes.push(format!("AI 编了没给过的数字或用了广告法不让用的词，这几句扔了：{}", copy.dropped.join("；")));
        }

        step(2, "做画面")?;
        let mark = self.editor.history_position();
        let mut changed = Vec::new();
        let mut clean = |s: String| {
            let (t, hits) = yunxin_ai::facts::tidy_words(&s);
            changed.extend(hits);
            t
        };
        let captions = !voice_off && f.get("captions") != Some(&Value::Bool(false));
        let mut film = json!({ "template": set, "photos": files, "phone": said(f, "phone"), "address": said(f, "address"), "theme": said(f, "theme"), "mode": said(f, "mode"), "shape": said(f, "shape"), "captions": false });
        if promo {
            let offers: Vec<String> = listed(&f["offers"]).into_iter().map(&mut clean).collect();
            film.as_object_mut().unwrap().extend(json!({ "title": clean(said(f, "title")), "offers": offers, "was": said(f, "was"), "now": said(f, "now"), "deadline": said(f, "deadline"), "button": clean(said(f, "button")), "brand": said(f, "brand") }).as_object().cloned().unwrap_or_default());
        } else {
            film.as_object_mut().unwrap().extend(json!({ "name": clean(said(f, "name")), "tagline": copy.tagline, "points": copy.points, "price": said(f, "price"), "priceNote": clean(said(f, "priceNote")), "cta": clean(said(f, "cta")), "shop": said(f, "brand") }).as_object().cloned().unwrap_or_default());
        }
        if !changed.is_empty() {
            notes.push(format!("广告法不让用的词换掉了：{}", changed.join("、")));
        }
        let mut made = self.make_film(&film)?;
        if made.data["ask"] == true {
            film["mode"] = json!(if made.data["again"] == true { "again" } else { "append" });
            made = self.make_film(&film)?;
        }
        if self.one_click.is_none() {
            self.one_click = Some(mark);
        }
        let film_id = Id::from(made.data["clip"].as_str().unwrap_or_default());
        let from = secs(made.data["from"].as_f64().unwrap_or(0.0));
        let mut lines = vec![made.lines[0].clone()];

        step(3, "配音")?;
        self.clean_voice()?;
        let mut voiced = false;
        let say = copy.voice.trim();
        if voice_off {
            lines.push("没选配音".into());
        } else if say.is_empty() {
            lines.push("没有可念的话，没配音".into());
        } else {
            let existing: std::collections::HashSet<_> = self.project().tracks.iter().flat_map(|t| &t.clips)
                .filter(|c| c.id != film_id && matches!(c.source, Source::Template { .. })).map(|c| c.id.clone()).collect();
            match self.voice_over(say, f.get("voiceId").and_then(Value::as_str), Some(from), captions, VOICE_TRACKS, Some(std::slice::from_ref(&film_id)), r) {
                Ok(v) => {
                    voiced = true;
                    lines.extend(v.lines);
                    if v.data["cues"].as_u64().unwrap_or(0) > 0 {
                        self.place_voice_captions(&existing)?;
                        made.data["captions"] = json!(true);
                    }
                }
                Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
                Err(e) => lines.push(format!("没配上音：{}", e.message)),
            }
        }

        step(4, "配乐")?;
        if f.get("music") == Some(&Value::Bool(false)) {
            self.clean_music()?;
            lines.push("没要配乐".into());
        } else {
            match self.music(set).and_then(|m| {
                let ids: Vec<Id> = m.data["clips"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
                if voiced && !ids.is_empty() {
                    self.duck(&ids)?;
                }
                Ok(m)
            }) {
                Ok(m) => lines.push(m.lines.join("，")),
                Err(e) => lines.push(format!("没配上乐：{e}")),
            }
        }
        r.report("一键成片", 5, 5, "做好了");
        lines.extend(notes);
        lines.push(format!("片长 {}。不满意可以整个撤回", fmt_time(yunxin_core::duration(self.project()))));
        Ok(Reply::new(lines, json!({ "film": made.data, "voice": voiced, "copy": copy })))
    }

    fn place_voice_captions(&mut self, existing: &std::collections::HashSet<Id>) -> Result<()> {
        let st = &self.project().stage;
        let y = if st.width > st.height { yunxin_render_text::caption::Place::Bottom.center_y(st.width, st.height) as f64 } else { band_y(st.height) };
        let mut ops: Vec<Op> = self.project().tracks.iter().filter(|t| t.name == VOICE_TRACKS.1 && !t.locked).map(|t| Op::SetTrack { track: t.id.clone(), path: "/caption_style/transform/y".into(), value: json!(y) }).collect();
        for c in self.project().tracks.iter().flat_map(|t| &t.clips).filter(|c| !existing.contains(&c.id)) {
            if let Source::Template { params, .. } = &c.source {
                let mut params = params.clone();
                params["captions"] = json!(true);
                ops.push(Op::Set { clip: c.id.clone(), path: "/source/params".into(), value: params });
            }
        }
        if !ops.is_empty() {
            self.apply(&ops, "配音字幕放好位置")?;
        }
        Ok(())
    }

    pub(crate) fn clean_voice(&mut self) -> Result<Vec<Id>> {
        let mine: Vec<Id> = self.project().tracks.iter().filter(|t| (t.name == VOICE_TRACKS.0 || t.name == VOICE_TRACKS.1) && !t.locked).flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
        if !mine.is_empty() {
            self.apply(&[Op::Delete { clips: mine.clone(), ripple: false }], "去掉配音")?;
        }
        Ok(mine)
    }

    pub(crate) fn fit_to_voice(&mut self, shots: &[Id], voice_end: Us) -> Result<Option<String>> {
        let found = |p: &yunxin_core::Project, id: &Id| yunxin_core::query::find_clip(p, id).map(|(t, c)| (t.id.clone(), c.clone())).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")));
        let mut list = shots.iter().map(|id| found(self.project(), id)).collect::<Result<Vec<_>>>()?;
        list.sort_by_key(|(_, c)| c.start);
        let (Some((_, first)), Some((_, last))) = (list.first(), list.last()) else { return Ok(None) };
        let need = voice_end + 500_000;
        let (from, end, last) = (first.start, last.end(), last.id.clone());
        if end >= need {
            return Ok(None);
        }
        let k = ((need - from) as f64 / (end - from).max(1) as f64).clamp(1.0, 1.4);
        let mut said = vec![];
        if k > 1.0 {
            let mut ops = Vec::new();
            for (_, c) in list.iter().rev() {
                match c.speed {
                    Speed::Constant(v) if c.takes_speed() => ops.push(Op::SetSpeed { clip: c.id.clone(), speed: Speed::Constant(v / k), ripple: true }),
                    _ if c.source.is_still() => ops.push(Op::Trim { clip: c.id.clone(), edge: yunxin_core::Edge::End, to: c.start + (c.len() as f64 * k).round() as Us, ripple: true }),
                    _ => said.push(format!("{} 是曲线变速，没放慢", c.id)),
                }
            }
            let notes: Vec<String> = ops.iter().map(|_| "画面跟着配音拉长".to_string()).collect();
            self.apply_noted(&ops, &notes, "画面跟着配音拉长")?;
            said.insert(0, format!("配音比画面长，画面放慢到 {:.2} 倍", 1.0 / k));
        }
        let (track, c) = found(self.project(), &last)?;
        let more = need - c.end();
        if more > 20_000 {
            let d = c.source.duration().unwrap_or(c.src_out);
            let op = match &c.source {
                Source::Template { .. } => {
                    let hold = (more / 10).clamp(500_000, 1_500_000).min(d);
                    let mut x = Clip::new(Id::default(), c.source.clone(), c.end(), d - hold, d);
                    x.speed = Speed::Constant((hold as f64 / more as f64).max(0.1));
                    x.name = format!("{}（结尾多停）", c.name);
                    said.push(format!("最后一页多停 {:.1} 秒", to_secs(more.min(hold * 10))));
                    Some(Op::InsertClip { track, at: c.end(), clip: x })
                }
                Source::Video { path, .. } => {
                    let m = c.moment_at((c.end() - 40_000).max(c.start));
                    let mut x = Clip::new(Id::default(), Source::Freeze { path: path.clone(), at: m }, c.end(), 0, more);
                    x.face_mask = c.face_mask.as_ref().map(|f| f.still_at(m, c.source.duration()));
                    x.visual = yunxin_core::Visual { anim: Default::default(), ..c.visual.clone() };
                    x.name = "定格（等配音说完）".into();
                    said.push(format!("最后一个镜头定格 {:.1} 秒", to_secs(more)));
                    Some(Op::InsertClip { track, at: c.end(), clip: x })
                }
                s if s.is_still() => {
                    said.push(format!("最后一张多停 {:.1} 秒", to_secs(more)));
                    Some(Op::Trim { clip: c.id.clone(), edge: yunxin_core::Edge::End, to: c.end() + more, ripple: true })
                }
                _ => {
                    said.push(format!("最后一段（{}）没法多停，配音最后 {:.1} 秒没有画面", c.source.label(), to_secs(more)));
                    None
                }
            };
            if let Some(op) = op {
                self.apply_noted(&[op], &["画面等配音说完".into()], "画面跟着配音拉长")?;
            }
        }
        Ok(Some(said.join("，")).filter(|s| !s.is_empty()))
    }
}
