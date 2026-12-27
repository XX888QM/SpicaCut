
use crate::koubo::{bare as bare_text, MarkInput, PAUSE_TO};
use crate::session::{io_err, oops, Reply, Session};
use crate::beat::{meta, set_meta, src_key};
use serde_json::{json, Value};
use std::path::Path;
use yunxin_ai::brain::{self, Line, Plan};
use yunxin_core::{to_secs, Clip, Error, Id, Op, Reporter, Result, Source, TrackKind, Us};

pub trait Brain {
    fn koubo(&self, lines: &[Line]) -> std::result::Result<Plan, String>;
    fn copy(&self, _kind: brain::CopyKind, _facts: &brain::Facts, _files: usize) -> std::result::Result<brain::AdCopy, String> {
        Err("这个 AI 不会写文案".into())
    }
    fn translate(&self, _lines: &[String], _to: talk::two::Lang) -> std::result::Result<Vec<String>, String> {
        Err("这个 AI 不会翻译".into())
    }
    fn cover(&self, _ask: &yunxin_ai::cover::CoverAsk) -> std::result::Result<Vec<yunxin_ai::cover::Design>, String> {
        Err("这个 AI 不会设计封面".into())
    }
}

pub struct AiBrain(pub yunxin_ai::ChatClient);

impl Brain for AiBrain {
    fn koubo(&self, lines: &[Line]) -> std::result::Result<Plan, String> {
        let client = self.0.clone();
        let lines = lines.to_vec();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            rt.block_on(brain::koubo_plan(&client, &lines, &yunxin_ai::CancellationToken::new())).map_err(|e| e.to_string())
        })
        .join()
        .map_err(|_| "AI 那步出错了".to_string())?
    }
    fn copy(&self, kind: brain::CopyKind, facts: &brain::Facts, files: usize) -> std::result::Result<brain::AdCopy, String> {
        let (client, facts) = (self.0.clone(), facts.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            rt.block_on(brain::write_copy(&client, kind, &facts, files, &yunxin_ai::CancellationToken::new())).map_err(|e| e.to_string())
        })
        .join()
        .map_err(|_| "AI 那步出错了".to_string())?
    }
    fn translate(&self, lines: &[String], to: talk::two::Lang) -> std::result::Result<Vec<String>, String> {
        let (client, lines) = (self.0.clone(), lines.to_vec());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            let ask = talk::two::translate_ask(&lines, to);
            let n = lines.len();
            rt.block_on(brain::ask_json(&client, &ask, &[], |v| talk::two::translations(v, n), &yunxin_ai::CancellationToken::new())).map_err(|e| e.to_string())
        })
        .join()
        .map_err(|_| "AI 那步出错了".to_string())?
    }
    fn cover(&self, ask: &yunxin_ai::cover::CoverAsk) -> std::result::Result<Vec<yunxin_ai::cover::Design>, String> {
        let (client, ask) = (self.0.clone(), ask.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            rt.block_on(yunxin_ai::cover::design(&client, &ask, &yunxin_ai::CancellationToken::new())).map_err(|e| e.to_string())
        })
        .join()
        .map_err(|_| "AI 那步出错了".to_string())?
    }
}

#[derive(Clone, Debug, Default)]
pub struct OneClick {
    pub kind: String,
    pub files: Vec<String>,
    pub fields: Value,
    pub answer: Option<String>,
    pub ask: bool,
}

const MUSIC_TRACK: &str = "配乐";
const LOUDEST: f64 = 5.0;
const MUSIC_MARK: &str = "配乐《";
const VIDEO_EXT: [&str; 8] = ["mp4", "mov", "m4v", "mkv", "avi", "webm", "mts", "3gp"];

pub const MUSIC_KINDS: [(&str, &str, &[&str]); 3] = [("koubo", "口播", &["温暖", "轻快"]), ("product", "产品介绍", &["轻快", "科技", "温暖"]), ("promo", "活动促销", &["动感", "轻快", "大气"])];

fn said(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_string()
}

struct Gap {
    after: i64,
    at: f64,
    to: f64,
    long: bool,
}

fn gaps_of(read: &Value) -> Vec<Gap> {
    let lines = read["lines"].as_array().cloned().unwrap_or_default();
    let Some(first) = lines.first() else { return vec![] };
    let f = |l: &Value, k: &str| l[k].as_f64().unwrap_or(0.0);
    let head = f(read, "head");
    let end_line = lines.last().map(|l| l["line"].as_i64().unwrap_or(0));
    let mut out = Vec::new();
    if !read["headNoisy"].as_bool().unwrap_or(false) {
        out.push(Gap { after: 0, at: f(first, "at") - head, to: f(first, "at"), long: head > 3.0 });
    }
    for l in lines.iter().filter(|l| !l["noisy"].as_bool().unwrap_or(false)) {
        let at = l["end"].as_f64().unwrap_or(f(l, "at"));
        let n = l["line"].as_i64().unwrap_or(0);
        out.push(Gap { after: n, at, to: at + f(l, "pause"), long: f(l, "pause") > if Some(n) == end_line { 3.0 } else { 5.0 } });
    }
    out.retain(|g| g.to - g.at > 0.8);
    out
}

fn swallows(x: &brain::Cut, g: &Gap, lines: &[Line]) -> bool {
    let Some(i) = lines.iter().position(|l| l.line == x.line) else { return false };
    let q = bare_text(x.quote.as_deref().unwrap_or(""));
    let t = bare_text(&lines[i].text);
    let (head, tail) = (q.is_empty() || t.starts_with(&q), q.is_empty() || t.ends_with(&q));
    let prev = if i > 0 { lines[i - 1].line } else { 0 };
    (head && g.after == prev) || (tail && g.after >= x.line && g.after <= x.to_line.unwrap_or(x.line))
}

fn spaced(list: Vec<brain::Placed>, gap: f64) -> Vec<brain::Placed> {
    let mut out: Vec<brain::Placed> = Vec::new();
    for p in list {
        if out.last().is_none_or(|l| p.at - l.at >= gap) {
            out.push(p);
        }
    }
    out
}

fn lines_of(read: &Value) -> Vec<Line> {
    serde_json::from_value(read["lines"].clone()).unwrap_or_default()
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

fn step(r: &Reporter, n: u64, name: &str) -> Result<()> {
    r.check()?;
    r.report("一键成片", n, 7, name);
    Ok(())
}

impl Session {
    pub fn one_click(&mut self, o: &OneClick, brain: Option<&dyn Brain>, r: &Reporter) -> Result<Reply> {
        let before = self.editor.depth();
        let start = self.editor.history_position();
        let checkpoint = (!o.ask).then(|| (self.editor.clone(), self.one_click));
        let limit = std::mem::replace(&mut self.editor.limit, usize::MAX);
        let original = self.one_click;
        self.one_click = original.filter(|&mark| mark >= start - before && mark < start);
        let got = self.one_click_steps(o, brain, r);
        self.editor.limit = limit;
        if let (Err(_), Some((editor, mark))) = (&got, checkpoint) {
            let changed = self.editor.project != editor.project || self.one_click != mark || self.editor.history() != editor.history();
            self.editor = editor;
            self.one_click = mark;
            if changed {
                self.tell("一键成片", &[], &[], &[]);
                self.autosave()?;
            }
            return got;
        }
        if self.editor.depth() > before {
            self.editor.squash(before, "一键成片");
            self.editor.trim_history();
            self.one_click = Some(self.one_click.unwrap_or(start).min(start));
            self.autosave()?;
        } else {
            self.one_click = original;
        }
        got
    }

    fn one_click_steps(&mut self, o: &OneClick, brain: Option<&dyn Brain>, r: &Reporter) -> Result<Reply> {
        match if o.kind.is_empty() { "koubo" } else { o.kind.as_str() } {
            "koubo" => {}
            "product" | "promo" => return self.one_click_ad(o, brain, r),
            k => return Err(oops(format!("一键成片的 kind 是 koubo（口播）、product（产品介绍）或 promo（活动促销），不认识 {k}"))),
        }
        let mark = self.editor.history_position();
        let mut notes: Vec<String> = Vec::new();

        step(r, 0, "看素材")?;
        let mut files = o.files.clone();
        let on_timeline = self.project().tracks.iter().flat_map(|t| &t.clips).any(|c| matches!(c.source, Source::Video { .. }));
        if files.is_empty() && !on_timeline {
            files = videos_in(&self.dir.join("assets")).into_iter().map(|f| format!("assets/{f}")).collect();
        }
        for f in &files {
            if !self.abs(f).exists() {
                return Err(oops(format!("素材不见了：{f}")));
            }
        }
        let videos: Vec<String> = files.iter().filter(|f| self.probe(f).is_ok_and(|m| m.kind == yunxin_media::MediaKind::Video)).cloned().collect();
        if files.len() > videos.len() {
            notes.push("口播只用视频，别的素材没放进去".into());
        }
        let placed = self.place_videos(&videos)?;
        let mut srcs: Vec<(String, f64)> = Vec::new();
        for c in self.project().tracks.iter().filter(|t| !t.hidden && !t.muted).flat_map(|t| &t.clips) {
            if let (Source::Video { path, .. }, false) = (&c.source, c.reverse || c.disabled) {
                if !srcs.iter().any(|s| &s.0 == path) && self.probe(path).is_ok_and(|m| m.audio.is_some()) {
                    srcs.push((path.clone(), to_secs(c.start)));
                }
            }
        }
        if srcs.is_empty() {
            return Err(oops("没有带声音的视频。先把口播视频导进来"));
        }
        if self.one_click.is_none() || placed > 0 {
            self.one_click = Some(mark);
        }

        step(r, 1, "听你说了什么")?;
        let mut heard: Vec<(String, f64)> = Vec::new();
        let hot: Vec<String> = [said(&o.fields, "brand")].into_iter().filter(|b| !b.is_empty()).collect();
        for (src, at) in &srcs {
            match self.listen_hot(Some(src), false, &hot, r) {
                Ok(got) if got.data["lines"].as_array().is_some_and(|l| !l.is_empty()) => heard.push((src.clone(), *at)),
                Ok(_) => {}
                Err(e) if e.message.contains("没听到说话") || e.message.contains("没有声音") => notes.push(e.message),
                Err(e) => return Err(e),
            }
        }
        if heard.is_empty() {
            return Ok(Reply::new(vec!["没听到说话，口播的步骤都跳过了".into()], json!({})));
        }

        step(r, 2, "找口误、想标题")?;
        let mut plans: Vec<Option<Plan>> = Vec::new();
        for (i, (src, _)) in heard.iter().enumerate() {
            let lines = lines_of(&self.read_talk(Some(src))?.data);
            let plan = if let Some(a) = o.answer.as_deref().filter(|_| i == 0) {
                let v: Value = serde_json::from_str(a.trim()).map_err(|e| oops(format!("answer 不是 JSON：{e}")))?;
                Some(brain::read_plan(&v, &lines).map_err(|e| oops(format!("answer 不对：{e}")))?)
            } else if let Some(b) = brain {
                match b.koubo(&lines) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        notes.push(format!("AI 没回来（{e}），按规则找的口误，没想标题"));
                        None
                    }
                }
            } else if o.ask {
                let (prompt, inputs) = brain::koubo_prompt(&lines);
                return Ok(Reply::new(vec!["这一步要你来想：找口误、想标题、重点词".into()], json!({ "ask": { "prompt": prompt, "inputs": inputs } })));
            } else {
                if i == 0 {
                    notes.push("没设 AI：口误、停顿按规则剪的，标题只用你填的，没加重点词".into());
                }
                None
            };
            plans.push(plan);
        }

        step(r, 3, "剪掉口误和停顿")?;
        let (mut places, mut gone) = (0, 0.0);
        for ((src, _), plan) in heard.iter().zip(&plans) {
            let read = self.read_talk(Some(src))?.data;
            let lines = lines_of(&read);
            let got = match plan {
                Some(plan) => {
                    let gaps = gaps_of(&read);
                    let (mut sure, mut maybe) = (Vec::new(), plan.unsure.clone());
                    for x in brain::usable(&plan.cuts, &lines) {
                        if gaps.iter().any(|g| g.long && swallows(&x, g, &lines)) {
                            maybe.push(brain::Cut { reason: format!("{}，但旁边停了很久", x.reason), ..x });
                        } else {
                            sure.push(x);
                        }
                    }
                    for u in &maybe {
                        notes.push(format!("拿不准要不要剪：第 {} 行「{}」（{}）", u.line, u.quote.clone().unwrap_or_default(), u.reason));
                    }
                    let whole = |n: i64| sure.iter().any(|x| x.quote.is_none() && n >= x.line && n <= x.to_line.unwrap_or(x.line));
                    let mut input: Vec<MarkInput> = sure.iter().filter_map(|x| serde_json::from_value(json!({ "line": x.line, "toLine": x.to_line, "quote": x.quote, "occurrence": x.occurrence, "kind": x.kind, "reason": x.reason })).ok()).collect();
                    for g in gaps.iter().filter(|g| !g.long && !whole(g.after)) {
                        input.push(MarkInput { line: g.after as usize, to_line: None, quote: None, occurrence: None, kind: talk::marks::Kind::Pause, reason: Some("停顿太长".into()), keep: Some(PAUSE_TO), force: false });
                    }
                    self.mark(Some(src), &input, None, false)?
                }
                None => self.mark_auto(Some(src), PAUSE_TO)?,
            };
            let (cut, length) = (got.data["cut"].as_f64().unwrap_or(0.0), got.data["length"].as_f64().unwrap_or(0.0));
            if cut > length / 2.0 {
                notes.push(format!("要剪掉 {} 秒，超过一半，没敢剪。去「口播」那一页看一眼，划掉的就是要剪的", cut.round()));
                continue;
            }
            if got.data["places"].as_u64().unwrap_or(0) == 0 {
                continue;
            }
            let done = self.cut_talk(Some(src))?;
            places += done.data["cuts"].as_u64().unwrap_or(0);
            gone += done.data["seconds"].as_f64().unwrap_or(0.0);
            notes.extend(done.lines.into_iter().skip(1));
        }

        step(r, 4, "加字幕")?;
        let cues = self.captions(None)?.data["cues"].as_u64().unwrap_or(0);

        step(r, 5, "加标题和重点词")?;
        let f = &o.fields;
        let (mut title, mut sub) = (said(f, "title"), said(f, "sub"));
        let (mut keywords, mut chapters) = (Vec::new(), Vec::new());
        for ((src, at), plan) in heard.iter().zip(&plans) {
            let Some(plan) = plan else { continue };
            if title.is_empty() {
                title = plan.title.clone();
                if sub.is_empty() {
                    sub = plan.sub.clone();
                }
            }
            let lines = lines_of(&self.read_talk(Some(src))?.data);
            let (k, c) = brain::on_film(plan, &lines, *at);
            keywords.extend(k);
            chapters.extend(c);
        }
        let keywords: Vec<brain::Placed> = spaced(keywords, 2.8).into_iter().take(8).collect();
        let chapters: Vec<brain::Placed> = spaced(chapters, 4.0);
        let pack = self.put_titles(&title, &sub, &keywords, &chapters, f)?;

        step(r, 6, "配乐")?;
        let music = if f.get("music") == Some(&Value::Bool(false)) {
            self.clean_music()?;
            "没要配乐".to_string()
        } else {
            match self.music("koubo").and_then(|m| {
                let ids: Vec<Id> = m.data["clips"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
                if !ids.is_empty() {
                    self.duck(&ids)?;
                }
                Ok(m)
            }) {
                Ok(m) => m.lines.join("，"),
                Err(e) => format!("没配上乐：{e}"),
            }
        };
        r.report("一键成片", 7, 7, "做好了");
        let mut lines = vec![
            if places > 0 { format!("剪了 {places} 处，短了 {gone:.1} 秒") } else { "没有要剪的".into() },
            format!("{cues} 条字幕"),
            if title.is_empty() { "没想标题".into() } else { format!("标题「{title}」") },
        ];
        if !keywords.is_empty() {
            lines.push(format!("{} 个重点词", keywords.len()));
        }
        lines.push(pack);
        lines.push(music);
        lines.extend(notes);
        lines.push(format!("片长 {}。不满意可以整个撤回", yunxin_core::fmt_time(yunxin_core::duration(self.project()))));
        Ok(Reply::new(lines, json!({ "cuts": places, "seconds": gone, "cues": cues, "title": title, "keywords": keywords.len() })))
    }

    fn put_titles(&mut self, title: &str, sub: &str, keywords: &[brain::Placed], chapters: &[brain::Placed], f: &Value) -> Result<String> {
        let cue = |p: &brain::Placed| yunxin_templates::make::Cue { at: p.at, text: p.text.clone(), sub: String::new() };
        let mut texts = std::collections::BTreeMap::new();
        if !title.is_empty() {
            texts.insert("title".to_string(), title.to_string());
            texts.insert("sub".to_string(), sub.to_string());
        }
        let brand = said(f, "brand");
        let mut put = |k: &str, v: String| {
            if !v.is_empty() {
                texts.insert(k.to_string(), v);
            }
        };
        put("brand", brand.clone());
        put("phone", said(f, "phone"));
        put("person", said(f, "person"));
        put("role", said(f, "role"));
        let input = yunxin_templates::make::MakeInput {
            texts,
            keywords: keywords.iter().map(cue).collect(),
            chapters: if chapters.len() > 1 { chapters.iter().map(cue).collect() } else { vec![] },
            end: brand.is_empty().then_some(false),
            ..Default::default()
        };
        Ok(self.pack_talk(input, &said(f, "theme"), None)?.lines.join("，"))
    }

    fn our_music(&self) -> Vec<Id> {
        self.project().tracks.iter().flat_map(|t| &t.clips).filter(|c| c.name.starts_with(MUSIC_MARK)).map(|c| c.id.clone()).collect()
    }

    pub fn clean(&mut self, what: &str) -> Result<Reply> {
        match what {
            "music" => self.clean_music(),
            "voice" => {
                let gone = self.clean_voice()?;
                if gone.is_empty() {
                    return Err(oops("片子里没有一键成片配的音"));
                }
                Ok(Reply::new(vec![format!("去掉了一键成片的配音（{} 段，连配音字幕）", gone.len())], json!({ "removed": gone })))
            }
            w => Err(oops(format!("what 是 voice（配音）或 music（配乐），不认识 {w}"))),
        }
    }

    pub fn clean_music(&mut self) -> Result<Reply> {
        let mine = self.our_music();
        if !mine.is_empty() {
            self.apply(&[Op::Delete { clips: mine.clone(), ripple: false }], "去掉配乐")?;
        }
        Ok(Reply::new(vec![format!("去掉了 {} 段配乐", mine.len())], json!({ "removed": mine })))
    }

    pub fn music(&mut self, kind: &str) -> Result<Reply> {
        let mine = self.our_music();
        let p = self.project();
        let end = p.tracks.iter().filter(|t| t.kind != TrackKind::Caption).flat_map(|t| &t.clips).filter(|c| !mine.contains(&c.id)).map(|c| c.end()).max().unwrap_or(0);
        if end <= yunxin_core::SECOND {
            return Err(oops("片子还是空的，没处配乐"));
        }
        let own: Vec<Id> = self.music_beds().into_iter().filter(|c| !mine.contains(c)).collect();
        if !own.is_empty() {
            return Ok(Reply::new(vec!["片子里已经有配乐了，就用它".into()], json!({ "clips": own, "name": "" })));
        }
        let Some((src, name)) = self.pick_music(kind, to_secs(end))? else {
            return Ok(Reply::new(vec!["软件里没带合适的音乐，这次没配乐。可以自己拖一首进来".into()], json!({ "clips": [] })));
        };
        let long = self.source_of(&src)?.duration().unwrap_or(0);
        if long <= 5 * yunxin_core::SECOND {
            return Ok(Reply::new(vec!["配乐打不开，这次没配乐".into()], json!({ "clips": [] })));
        }
        let mut ops = Vec::new();
        if !mine.is_empty() {
            ops.push(Op::Delete { clips: mine, ripple: false });
        }
        let track = match p.tracks.iter().find(|t| t.kind == TrackKind::Audio && t.name == MUSIC_TRACK && !t.locked) {
            Some(t) => t.id.clone(),
            None => {
                let id = Id((p.next_id + 1..).map(|n| format!("music{n}")).find(|x| !p.id_taken(x)).unwrap_or_default());
                ops.push(Op::AddTrack { kind: TrackKind::Audio, at: Some(0), name: MUSIC_TRACK.into(), id: Some(id.clone()) });
                id
            }
        };
        let mut x: Us = 0;
        let mut n = 0;
        while end - x > if x > 0 { 3 * yunxin_core::SECOND } else { 0 } {
            let len = long.min(end - x);
            let last = end - x - len <= 3 * yunxin_core::SECOND;
            let mut c = Clip::new(Id::default(), Source::Audio { path: src.clone(), duration: Some(long), stream: None }, x, 0, len);
            c.name = format!("{MUSIC_MARK}{name}》");
            c.audio.volume = 0.7;
            c.audio.fade_in = if x == 0 { 500_000 } else { 0 };
            c.audio.fade_out = if last { (len / 3).min(2_500_000) } else { 0 };
            ops.push(Op::AddClip { track: track.clone(), clip: c });
            x += long;
            n += 1;
        }
        let ids = self.apply(&ops, "配乐")?;
        let clips: Vec<String> = ids.iter().rev().take(n).rev().map(|i| i.0.clone()).collect();
        Ok(Reply::new(vec![format!("配乐《{name}》，软件自带，CC0（可商用，不用署名）")], json!({ "clips": clips, "name": name })))
    }

    fn pick_music(&self, kind: &str, seconds: f64) -> Result<Option<(String, String)>> {
        let Some(shelf) = &self.config.library_dir else { return Ok(None) };
        let Ok(index) = std::fs::read_to_string(shelf.join("index.json")) else { return Ok(None) };
        let all: Value = serde_json::from_str(&index).unwrap_or_default();
        let moods = MUSIC_KINDS.iter().find(|k| k.0 == kind).ok_or_else(|| oops(format!("配乐的 kind 不认得 {kind}")))?.2;
        let rank = |m: &Value| {
            let mood = m["mood"].as_str().unwrap_or("");
            match moods.iter().position(|x| mood.starts_with(x)) {
                Some(i) if !mood.contains("紧张") => i,
                _ => 9,
            }
        };
        let file = |m: &Value| m["file"].as_str().map(|f| f.rsplit('/').next().unwrap_or(f).to_string());
        let mut fit: Vec<(usize, String, &Value)> = all["music"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["license"] == "CC0-1.0" && rank(m) < 9 && file(m).is_some_and(|f| shelf.join("music").join(f).exists()))
            .map(|m| (rank(m) + usize::from(m["seconds"].as_f64().unwrap_or(0.0) < seconds), m["id"].as_str().unwrap_or("").to_string(), m))
            .collect();
        fit.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        fit.truncate(6);
        if fit.is_empty() {
            return Ok(None);
        }
        let m = fit[(fnv(&self.dir.to_string_lossy()) % fit.len() as u64) as usize].2;
        let f = file(m).unwrap_or_default();
        let rel = format!("assets/云鑫/配乐/{f}");
        if !self.abs(&rel).exists() {
            std::fs::create_dir_all(self.abs("assets/云鑫/配乐")).map_err(|e| io_err("建不了配乐目录", e))?;
            std::fs::copy(shelf.join("music").join(&f), self.abs(&rel)).map_err(|e| io_err("拷不了配乐", e))?;
        }
        Ok(Some((rel, m["name"].as_str().unwrap_or(&f).to_string())))
    }

    pub fn speech_runs(&self, skip: &[Id]) -> Result<Vec<(Us, Us)>> {
        let p = self.project();
        let mut runs = Vec::new();
        let mut cache: std::collections::HashMap<String, yunxin_audio::duck::Speech> = Default::default();
        for t in p.tracks.iter().filter(|t| yunxin_core::query::track_audible(p, t)) {
            for c in t.clips.iter().filter(|c| !skip.contains(&c.id) && !c.disabled && !c.audio.muted && c.audio.volume > 0.0) {
                let (Source::Video { path, .. } | Source::Audio { path, .. }) = &c.source else { continue };
                if !cache.contains_key(path) {
                    let x = match self.pcm(path, 16000) {
                        Ok(x) => x,
                        Err(_) => continue,
                    };
                    cache.insert(path.clone(), yunxin_audio::duck::speech(&x, 16000));
                }
                for &(a, b) in &cache[path].runs {
                    let (a, b) = (a.max(c.src_in), b.min(c.src_out));
                    if b <= a {
                        continue;
                    }
                    if let (Some(x), Some(y)) = (c.time_of_moment(a), c.time_of_moment(b)) {
                        runs.push((x.min(y), x.max(y)));
                    }
                }
            }
        }
        runs.sort();
        Ok(runs)
    }

    pub fn music_beds(&self) -> Vec<Id> {
        let mine = self.our_music();
        let bed = |c: &Clip| {
            let s = format!("{} {}", c.source.path().unwrap_or(""), c.name).to_lowercase();
            ["music", "bgm", "配乐", "音乐", "伴奏", "歌曲", "背景乐"].iter().any(|w| s.contains(w))
        };
        let p = self.project();
        let own = p.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.locked).flat_map(|t| &t.clips).filter(|c| !mine.contains(&c.id) && !c.disabled && bed(c)).map(|c| c.id.clone());
        mine.iter().cloned().chain(own).collect()
    }

    pub fn duck(&mut self, clips: &[Id]) -> Result<Reply> {
        self.duck_with(clips, crate::sound::DUCK_SPEAK, crate::sound::DUCK_BETWEEN)
    }

    pub fn even(&mut self, clips: &[Id], target: f64) -> Result<Reply> {
        if !(-40.0..=-5.0).contains(&target) {
            return Err(oops("target 是响度（LUFS），一般 −14（短视频）或 −16（播客）"));
        }
        let p = self.project();
        let beds = if clips.is_empty() { self.music_beds() } else { vec![] };
        let picked: Vec<(Clip, bool)> = p
            .tracks
            .iter()
            .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Audio))
            .flat_map(|t| t.clips.iter().map(move |c| (c.clone(), t.locked)))
            .filter(|(c, _)| if clips.is_empty() { c.source.has_audio() && !c.audio.muted && c.audio.volume > 0.0 && !beds.contains(&c.id) } else { clips.contains(&c.id) })
            .collect();
        if !clips.is_empty() && picked.len() < clips.iter().collect::<std::collections::HashSet<_>>().len() {
            return Err(Error::not_found("有的片段找不到了，重新选一下"));
        }
        let (mut ops, mut skipped, mut short) = (Vec::new(), Vec::new(), Vec::new());
        for (c, locked) in &picked {
            let (path, stream) = match &c.source {
                Source::Video { path, .. } => (path, None),
                Source::Audio { path, stream, .. } => (path, *stream),
                _ => {
                    skipped.push(format!("{}（没有声音）", yunxin_core::query::display_name(c)));
                    continue;
                }
            };
            if *locked {
                skipped.push(format!("{}（轨道锁着）", yunxin_core::query::display_name(c)));
                continue;
            }
            let mut o = yunxin_media::AudioOpts::new(48_000, 1);
            (o.from, o.to, o.stream) = (to_secs(c.src_in), Some(to_secs(c.src_out)), stream);
            let x = yunxin_media::decode_audio(&self.tools()?, &self.abs(path), &o).unwrap_or_default();
            let lufs = if x.is_empty() { f64::NEG_INFINITY } else { yunxin_audio::loudness::measure(&x, 1, 48_000).integrated };
            if !lufs.is_finite() || lufs < -70.0 {
                skipped.push(format!("{}（听不到声音）", yunxin_core::query::display_name(c)));
                continue;
            }
            let v = (10f64.powf((target - lufs) / 20.0) * 1000.0).round() / 1000.0;
            if v > LOUDEST {
                short.push(yunxin_core::query::display_name(c));
            }
            ops.push(Op::Set { clip: c.id.clone(), path: "/audio/volume".into(), value: json!(v.clamp(0.0, LOUDEST)) });
        }
        if ops.is_empty() {
            return Err(oops(if skipped.is_empty() { "没有出声的片段可调".to_string() } else { format!("这些调不了：{}", skipped.join("、")) }));
        }
        let n = ops.len();
        self.apply(&ops, "响度统一")?;
        let mut lines = vec![format!("{n} 段调成一样响了（{target} LUFS）")];
        if !short.is_empty() {
            lines.push(format!("{} 原来太小声，只能调到最大（5 倍），再大底噪也跟着上来", short.join("、")));
        }
        if !skipped.is_empty() {
            lines.push(format!("没调的：{}", skipped.join("、")));
        }
        Ok(Reply::new(lines, json!({ "clips": n, "skipped": skipped, "short": short })))
    }

    pub fn beats(&mut self, clip: &Id, every: usize) -> Result<Reply> {
        self.beats_with(clip, every, 0.0)
    }

    pub fn beats_with(&mut self, clip: &Id, every: usize, bpm: f64) -> Result<Reply> {
        if !(0.0..=300.0).contains(&bpm) {
            return Err(oops("bpm 是速度（每分钟几拍），0–300，0 是自己认"));
        }
        if every == 0 {
            return Err(oops("every 要填每几拍：1、2 或 4"));
        }
        let c = yunxin_core::query::find_clip(self.project(), clip).ok_or_else(|| Error::not_found(format!("找不到片段 {clip}")))?.1.clone();
        let path = c.source.path().filter(|_| c.source.has_audio()).ok_or_else(|| oops("踩点要选一段音乐"))?;
        let x = self.pcm(path, yunxin_audio::beats::BEAT_RATE)?;
        let b = yunxin_audio::beats::find(&x, bpm);
        if !b.stable {
            return Err(oops("这段声音没有稳定的节拍，踩不了点"));
        }
        let p = self.project();
        let mut recs = beat_marks(p);
        let gone: Vec<Id> = p.markers.iter().filter(|m| is_my_beat(p, &c, m, &recs)).map(|m| m.id.clone()).collect();
        recs.retain(|r| !gone.contains(&r.id) && p.all_markers().any(|m| m.id == r.id));
        let mut ops: Vec<Op> = gone.iter().map(|id| Op::RemoveMarker { marker: id.clone() }).collect();
        let taken = |id: &Id| p.markers.iter().any(|m| &m.id == id && !gone.contains(id));
        let mut n = 0;
        for m in b.beats.iter().enumerate().filter(|(k, _)| k % every == b.strong % every).map(|(_, &m)| m) {
            let Some(at) = c.time_of_moment(m) else { continue };
            let id = (0..).map(|k| Id(if k == 0 { format!("beat-{clip}-{m}") } else { format!("beat-{clip}-{m}-{k}") })).find(|id| !taken(id)).expect("总有空的 id");
            recs.push(BeatMark { id: id.clone(), src: src_key(&c), at: m });
            ops.push(Op::AddMarker { at, label: "节拍".into(), id: Some(id) });
            n += 1;
        }
        if n == 0 {
            return Err(oops("没认出节拍"));
        }
        ops.push(set_meta(BEATS, &json!({ "marks": recs })));
        self.apply(&ops, "踩点")?;
        Ok(Reply::new(vec![format!("打了 {n} 个节拍标记")], json!({ "marks": n })))
    }

    pub fn beats_of_file(&self, clip: Option<&Id>, file: Option<&str>, bpm: f64) -> Result<Reply> {
        if !(0.0..=300.0).contains(&bpm) {
            return Err(oops("bpm 是速度（每分钟几拍），0–300，0 是自己认"));
        }
        let (path, id) = match file {
            Some(f) => (f.to_string(), None),
            None => {
                let id = clip.cloned().or_else(|| self.music_beds().into_iter().next()).ok_or_else(|| oops("拿不准哪段是配乐。请用 clip 选一段音乐，或用 file 指定文件"))?;
                let c = yunxin_core::query::find_clip(self.project(), &id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))?.1;
                (c.source.path().filter(|_| c.source.has_audio()).ok_or_else(|| oops("踩点要选一段音乐"))?.to_string(), Some(id))
            }
        };
        let b = yunxin_audio::beats::find(&self.pcm(&path, yunxin_audio::beats::BEAT_RATE)?, bpm);
        if !b.stable {
            return Err(oops("这段声音没有稳定的节拍，认不出拍子"));
        }
        let beats: Vec<f64> = b.beats.iter().map(|&m| (yunxin_core::to_secs(m) * 1000.0).round() / 1000.0).collect();
        let mut data = json!({ "bpm": b.bpm, "beats": beats, "strong": b.strong });
        if let Some(id) = id { data["clip"] = json!(id); }
        Ok(Reply::new(vec![format!("每分钟 {} 拍，{} 个拍子（文件里的秒，没打标记）", b.bpm, beats.len())], data))
    }
}

const BEATS: &str = "beats";

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct BeatMark {
    id: Id,
    src: String,
    at: Us,
}

fn beat_marks(p: &yunxin_core::Project) -> Vec<BeatMark> {
    serde_json::from_value(meta(p, BEATS)["marks"].clone()).unwrap_or_default()
}

fn is_my_beat(p: &yunxin_core::Project, c: &Clip, m: &yunxin_core::Marker, recs: &[BeatMark]) -> bool {
    let src = src_key(c);
    let near = |o: &Clip, at: Us| o.time_of_moment(at).is_some_and(|t| t.abs_diff(m.at) <= 1_000);
    let clips = || p.tracks.iter().flat_map(|t| &t.clips);
    match recs.iter().find(|r| r.id == m.id) {
        Some(r) => r.src == src && c.time_of_moment(r.at).is_some() && (near(c, r.at) || !clips().any(|o| o.id != c.id && src_key(o) == src && near(o, r.at))),
        None => {
            let Some(owner) = m.id.as_str().strip_prefix("beat-").and_then(|x| x.rsplit_once('-')).map(|(id, _)| id) else { return false };
            m.label == "节拍" && m.at >= c.start && m.at <= c.end() && clips().find(|o| o.id.as_str() == owner).is_none_or(|o| src_key(o) == src)
        }
    }
}

impl Session {
    pub(crate) fn pcm(&self, rel: &str, rate: u32) -> Result<Vec<f32>> {
        yunxin_media::decode_audio(&self.tools()?, &self.abs(rel), &yunxin_media::AudioOpts::new(rate, 1)).map_err(crate::session::media_err)
    }
}

fn videos_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.rsplit_once('.').is_some_and(|(_, e)| VIDEO_EXT.contains(&e.to_lowercase().as_str())))
        .collect();
    v.sort();
    v
}

impl From<Error> for Reply {
    fn from(e: Error) -> Self {
        Reply::new(vec![e.message], json!({ "error": format!("{:?}", e.code) }))
    }
}
