
use crate::session::{oops, Reply, Session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use yunxin_core::query::{display_name, find_clip};
use yunxin_core::speed::timeline_len;
use yunxin_core::{to_secs, Clip, Edge, Error, Id, Keyframe, Op, Project, Prop, Reporter, Result, Source, Speed, TrackKind, Us, SECOND};

const META: &str = "beat_fx";
const MARK: &str = "卡点·";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Rec {
    src: String,
    fx: String,
    prop: Prop,
    at: Us,
    value: f64,
}

pub(crate) fn src_key(c: &Clip) -> String {
    c.source.path().map(String::from).unwrap_or_else(|| serde_json::to_string(&c.source).unwrap_or_default())
}

fn recs(p: &Project) -> Vec<Rec> {
    serde_json::from_value(meta(p, META)["keys"].clone()).unwrap_or_default()
}

fn is_pulse(c: &Clip, prop: Prop, k: &Keyframe, recs: &[Rec], fx: Option<&str>) -> bool {
    recs.iter().any(|r| r.prop == prop && r.at == k.at && (r.value - k.value).abs() < 1e-9 && fx.is_none_or(|f| r.fx == f) && r.src == src_key(c))
}

fn strip(c: &Clip, recs: &[Rec], fx: Option<&str>) -> BTreeMap<Prop, Vec<Keyframe>> {
    c.keyframes
        .iter()
        .filter_map(|(p, ks)| {
            let left: Vec<Keyframe> = ks.iter().filter(|k| !is_pulse(c, *p, k, recs, fx)).cloned().collect();
            (left.len() != ks.len()).then_some((*p, left))
        })
        .collect()
}

fn set_keys(c: &Id, p: Prop, keys: &[Keyframe]) -> Op {
    Op::Set { clip: c.clone(), path: format!("/keyframes/{}", prop_key(p)), value: serde_json::to_value(keys).unwrap_or_default() }
}

pub(crate) fn picked(input: &Value) -> Vec<Id> {
    let mut v: Vec<Id> = input.get("clips").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(Id::from)).collect();
    if let Some(c) = input.get("clip").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        v.push(Id::from(c));
    }
    v.dedup();
    v
}

pub(crate) fn text<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

pub(crate) fn meta(p: &Project, key: &str) -> Value {
    p.meta.get(key).and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| json!({}))
}
pub(crate) fn set_meta(key: &str, v: &Value) -> Op {
    Op::SetProject { path: format!("/meta/{key}"), value: Value::String(v.to_string()) }
}

pub(crate) fn clip_of<'a>(p: &'a Project, id: &Id) -> Result<(usize, &'a Clip)> {
    let (t, c) = find_clip(p, id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}，重新选一下")))?;
    Ok((p.tracks.iter().position(|x| x.id == t.id).unwrap_or(0), c))
}

pub(crate) fn prop_key(p: Prop) -> String {
    serde_json::to_value(p).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn s1(t: Us) -> String {
    format!("{:.1}", to_secs(t))
}

fn every_of(input: &Value) -> Result<Option<usize>> {
    match input.get("every").or_else(|| input.get("per")) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().filter(|n| [1, 2, 4, 8].contains(n)).map(|n| Some(n as usize)).ok_or_else(|| oops(format!("every 是每几拍：1、2、4 或 8，不认识 {v}"))),
    }
}

struct Grid {
    all: Vec<Us>,
    k0: usize,
    every: usize,
    period: f64,
    end: Us,
    marks: bool,
}

impl Grid {
    fn at(&self, k: usize) -> Us {
        match self.all.get(k) {
            Some(&t) => t,
            None => self.all[self.all.len() - 1] + ((k + 1 - self.all.len()) as f64 * self.period).round() as Us,
        }
    }
    fn slot(&self) -> f64 {
        self.period * self.every as f64
    }
    fn next_cut(&self, t: Us) -> usize {
        let mut k = self.k0;
        while (self.at(k) as f64) < t as f64 + self.slot() / 2.0 {
            k += self.every;
        }
        k
    }
    fn last_within(&self, t: Us, room: Us) -> Option<usize> {
        let mut k = 0;
        let mut best = None;
        while self.at(k) <= t + room {
            if self.at(k) as f64 >= t as f64 + self.period / 2.0 {
                best = Some(k);
            }
            k += 1;
        }
        best
    }
}

fn room(c: &Clip) -> Option<Us> {
    if !c.takes_speed() {
        return None;
    }
    Some(match (&c.speed, c.source.duration()) {
        (Speed::Constant(_), Some(d)) => timeline_len(&c.speed, if c.reverse { c.src_out } else { d - c.src_in }),
        _ => c.len(),
    })
}

fn visual(p: &Project, ids: &[Id], what: &str) -> Result<Vec<(usize, Clip)>> {
    let mut out = Vec::new();
    for id in ids {
        let (ti, c) = clip_of(p, id)?;
        if p.tracks[ti].kind != TrackKind::Video {
            return Err(oops(format!("「{}」是{}，{what}只能用画面（视频、图片）", display_name(c), c.source.label())));
        }
        if p.tracks[ti].locked {
            return Err(oops(format!("「{}」所在的轨道锁着，先解锁", display_name(c))));
        }
        out.push((ti, c.clone()));
    }
    Ok(out)
}

fn main_pictures(p: &Project) -> Vec<Id> {
    p.tracks.iter().filter(|t| t.main).flat_map(|t| &t.clips).filter(|c| !c.disabled).map(|c| c.id.clone()).collect()
}

const TRACK_FX: [&str; 6] = ["shake", "strobe", "zoom-pulse", "glitch-shake", "rgb-split", "vignette-pulse"];

pub fn fx_choices() -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("zoom", "放大一下"), ("white", "闪白"), ("black", "闪黑"), ("blur", "虚一下")];
    v.extend(TRACK_FX.iter().filter_map(|id| yunxin_render_fx::effects::find(id)).map(|e| (e.id, e.name)));
    v
}

fn fx_list() -> String {
    fx_choices().iter().map(|(id, name)| format!("{id} {name}")).collect::<Vec<_>>().join(" / ")
}

type Pulse = (&'static str, Vec<(Prop, fn(f64, f64) -> f64)>, Us);

fn pulse_def(fx: &str) -> Option<Pulse> {
    let zoom: fn(f64, f64) -> f64 = |b, _| b * 1.14;
    let up: fn(f64, f64) -> f64 = |_, _| 1.0;
    let down: fn(f64, f64) -> f64 = |_, _| -1.0;
    let blur: fn(f64, f64) -> f64 = |b, s| b + 16.0 * s / 1080.0;
    Some(match fx {
        "zoom" => ("放大一下", vec![(Prop::ScaleX, zoom), (Prop::ScaleY, zoom)], 300_000),
        "white" => ("闪白", vec![(Prop::Exposure, up), (Prop::Brightness, up)], 250_000),
        "black" => ("闪黑", vec![(Prop::Brightness, down)], 250_000),
        "blur" => ("虚一下", vec![(Prop::Blur, blur)], 300_000),
        _ => return None,
    })
}

impl Session {
    fn grid(&self, music: Option<&str>, every: Option<usize>, dflt: usize, start: Option<usize>, r: &Reporter) -> Result<(Clip, Grid)> {
        let p = self.project();
        let id = match music {
            Some(m) => Id::from(m),
            None => self
                .music_beds()
                .into_iter()
                .next()
                .or_else(|| p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).map(|c| c.id.clone()).next())
                .ok_or_else(|| oops("片子里没有音乐：先放一段音乐（或者用 music 指定）"))?,
        };
        let c = clip_of(p, &id)?.1.clone();
        let path = c.source.path().filter(|_| c.source.has_audio()).ok_or_else(|| oops(format!("「{}」没有声音，卡点要一段音乐", display_name(&c))))?;
        let marks: Vec<Us> = p.markers.iter().filter(|m| m.label == "节拍" && m.at >= c.start && m.at <= c.end()).map(|m| m.at).collect();
        let from_marks = marks.len() >= 2;
        let (all, k0, every) = if from_marks {
            let every = every.unwrap_or(1);
            (marks, start.map_or(0, |s| s - 1), every)
        } else {
            r.report("认拍子", 0, 1, &format!("听「{}」的节奏", display_name(&c)));
            r.check()?;
            let x = self.pcm(path, yunxin_audio::beats::BEAT_RATE)?;
            r.check()?;
            let b = yunxin_audio::beats::find(&x, 0.0);
            if !b.stable {
                return Err(oops(format!("「{}」没有稳定的节拍（纯人声、环境声、很舒缓的音乐都会这样）。可以先在时间线上手动打「节拍」标记", display_name(&c))));
            }
            let every = every.unwrap_or(dflt);
            let mut got: Vec<(usize, Us)> = b.beats.iter().enumerate().filter(|(_, &m)| m >= c.src_in && m <= c.src_out).filter_map(|(k, &m)| c.time_of_moment(m).map(|t| (k, t))).collect();
            got.sort_by_key(|x| x.1);
            let k0 = match start {
                Some(s) => s - 1,
                None => got.iter().position(|(k, _)| k % every == b.strong % every).unwrap_or(0),
            };
            (got.into_iter().map(|x| x.1).collect(), k0, every)
        };
        if all.len() < 2 {
            return Err(oops(format!("「{}」露出来的这一截认不出几拍，换长一点的音乐", display_name(&c))));
        }
        if k0 >= all.len() {
            return Err(oops(format!("音乐只有 {} 拍，起点超了", all.len())));
        }
        let mut gaps: Vec<Us> = all.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0).collect();
        gaps.sort();
        let period = gaps.get(gaps.len() / 2).copied().unwrap_or(SECOND / 2).max(SECOND / 10) as f64;
        r.report("认拍子", 1, 1, "");
        Ok((c.clone(), Grid { all, k0, every, period, end: c.end(), marks: from_marks }))
    }

    pub fn beat_arrange(&mut self, input: &Value, r: &Reporter) -> Result<Reply> {
        let p = self.project();
        let ids = match picked(input) {
            v if v.is_empty() => main_pictures(p),
            v => v,
        };
        if ids.is_empty() {
            return Err(oops("先在时间线上选中要排的画面片段"));
        }
        let mut list = visual(p, &ids, "按拍子排")?;
        let ti = list[0].0;
        if list.iter().any(|(t, _)| *t != ti) {
            return Err(oops("选中的片段要在同一条轨道上"));
        }
        list.sort_by_key(|(_, c)| c.start);
        let start = match input.get("start") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_u64().filter(|n| *n >= 1).ok_or_else(|| oops("start 是从第几拍开始（1 = 第一拍）"))? as usize),
        };
        let (music, g) = self.grid(text(input, "music"), every_of(input)?, 4, start, r)?;
        let p = self.project();
        let track = &p.tracks[ti];
        let magnet = track.main && p.settings.magnet;

        struct Plan {
            id: Id,
            at: Us,
            end: Us,
            len: Us,
            on_beat: bool,
        }
        let (mut plans, mut short) = (Vec::new(), Vec::new());
        let (mut shift, mut prev_end) = (0, 0);
        for (i, (_, c)) in list.iter().enumerate() {
            let at = if magnet {
                c.start + shift
            } else if i == 0 {
                g.at(g.k0)
            } else {
                prev_end
            };
            let mut end = g.at(g.next_cut(at));
            let mut on_beat = true;
            if let Some(room) = room(c).filter(|&room| end - at > room) {
                match g.last_within(at, room) {
                    Some(k) => {
                        end = g.at(k);
                        short.push(format!("「{}」只有 {} 秒，少占了几拍", display_name(c), s1(room)));
                    }
                    None => {
                        end = at + c.len();
                        on_beat = false;
                        short.push(format!("「{}」只有 {} 秒，不到一拍，保持原长、没落在拍上", display_name(c), s1(c.len())));
                    }
                }
            }
            shift += end - at - c.len();
            prev_end = end;
            plans.push(Plan { id: c.id.clone(), at, end, len: c.len(), on_beat });
        }
        let (first, last) = (plans[0].at, prev_end);
        let mut ops = Vec::new();
        if magnet {
            for pl in &plans {
                if pl.end != pl.at + pl.len {
                    ops.push(Op::Trim { clip: pl.id.clone(), edge: Edge::End, to: pl.end, ripple: true });
                }
            }
        } else {
            let mine: Vec<&Id> = plans.iter().map(|pl| &pl.id).collect();
            if let Some(c) = track.clips.iter().find(|c| !mine.contains(&&c.id) && c.start < last && c.end() > first) {
                return Err(oops(format!("整批没有改：排好会压到同一条轨道上的「{}」（{}–{} 秒），先挪开它", display_name(c), s1(c.start), s1(c.end()))));
            }
            let mut far = p.tracks.iter().flat_map(|t| &t.clips).map(Clip::end).max().unwrap_or(0) + 60 * SECOND;
            for pl in &plans {
                ops.push(Op::Move { clip: pl.id.clone(), start: far, track: None });
                if pl.end - pl.at != pl.len {
                    ops.push(Op::Trim { clip: pl.id.clone(), edge: Edge::End, to: far + pl.end - pl.at, ripple: false });
                }
                far += pl.len.max(pl.end - pl.at) + 10 * SECOND;
            }
            ops.extend(plans.iter().map(|pl| Op::Move { clip: pl.id.clone(), start: pl.at, track: None }));
        }
        let (unpulse, gone) = self.unpulse(Some(&ids[..]), None);
        ops.extend(unpulse);
        if gone > 0 {
            let live = self.keep_live(&ops, recs(self.project()))?;
            ops.push(live);
        }
        if ops.is_empty() {
            return Ok(Reply::new(vec!["已经是按拍子排好的，没改".into()], json!({ "clips": [], "cuts": 0 })));
        }
        self.apply(&ops, "按拍子排画面")?;

        let cuts = plans.iter().filter(|pl| pl.on_beat).count();
        let over = plans.iter().filter(|pl| pl.end > g.end).count();
        let how = if g.marks { "按「节拍」标记" } else { "按认出的拍子" };
        let mut lines = vec![format!("按拍子排好了：{} 段画面，{cuts} 刀落在拍子上（{how}，每 {} 拍一段，{}–{} 秒）", plans.len(), g.every, s1(first), s1(last))];
        if over > 0 {
            lines.push(format!("有 {over} 段超出音乐，按节奏往后排了"));
        }
        if (last as f64) < g.end as f64 - g.slot() / 2.0 {
            lines.push(format!("音乐后面还有 {} 秒没有画面", s1(g.end - last)));
        }
        if !short.is_empty() {
            lines.push(format!("不够长的（没改倍速）：{}", short.join("；")));
        }
        if gone > 0 {
            lines.push("这些画面原来的卡点特效对不上拍了，已去掉，要的话重新加".into());
        }
        let clips: Vec<Value> = plans.iter().map(|pl| json!({ "id": pl.id, "at": to_secs(pl.at), "length": to_secs(pl.end - pl.at) })).collect();
        Ok(Reply::new(lines, json!({ "clips": clips, "cuts": cuts, "short": short, "over": over, "music": music.id })))
    }

    fn unpulse(&self, only: Option<&[Id]>, fx: Option<&str>) -> (Vec<Op>, usize) {
        let all = recs(self.project());
        let mut ops = Vec::new();
        let mut n = 0;
        for c in self.project().tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips) {
            if only.is_some_and(|o| !o.contains(&c.id)) {
                continue;
            }
            let left = strip(c, &all, fx);
            n += usize::from(!left.is_empty());
            ops.extend(left.iter().map(|(p, ks)| set_keys(&c.id, *p, ks)));
        }
        (ops, n)
    }

    fn keep_live(&self, ops: &[Op], mut all: Vec<Rec>) -> Result<Op> {
        let after = yunxin_core::apply(self.project(), ops)?.project;
        let clips = after.all_clips();
        all.retain(|r| clips.iter().any(|c| c.keyframes.get(&r.prop).is_some_and(|ks| ks.iter().any(|k| is_pulse(c, r.prop, k, std::slice::from_ref(r), None)))));
        all.sort_unstable_by(|a, b| (&a.src, &a.fx, a.prop, a.at).cmp(&(&b.src, &b.fx, b.prop, b.at)).then_with(|| a.value.total_cmp(&b.value)));
        all.dedup();
        Ok(set_meta(META, &json!({ "keys": all })))
    }

    pub fn beat_fx(&mut self, input: &Value, r: &Reporter) -> Result<Reply> {
        let fx = text(input, "fx").or_else(|| text(input, "effect"));
        if input.get("off") == Some(&Value::Bool(true)) {
            return self.beat_fx_off(input, fx);
        }
        let fx = fx.ok_or_else(|| oops(format!("fx 要填：{}", fx_list())))?;
        let p = self.project();
        let short = p.stage.width.min(p.stage.height) as f64;
        let keyed = pulse_def(fx);
        let effect = match keyed {
            Some(_) => None,
            None => Some(yunxin_render_fx::effects::find(fx).filter(|e| TRACK_FX.contains(&e.id)).ok_or_else(|| oops(format!("没有这个卡点特效：{fx}（能选：{}）", fx_list())))?),
        };
        let given = picked(input);
        let ids = if given.is_empty() { main_pictures(p) } else { given.clone() };
        let list = visual(p, &ids, "卡点特效")?;
        let (_, g) = self.grid(text(input, "music"), every_of(input)?, 1, None, r)?;
        let beats: Vec<Us> = (g.k0..g.all.len()).step_by(g.every).map(|k| g.all[k]).collect();
        let p = self.project();
        let frame = p.stage.fps.frame_us().max(1);
        let mut ops = Vec::new();
        let mut lines = Vec::new();

        let (count, touched) = if let Some((title, props, d)) = keyed {
            let old = recs(p);
            let mut added = Vec::new();
            let (mut n, mut done, mut skipped) = (0, Vec::new(), Vec::new());
            for (_, c) in &list {
                let hits: Vec<Us> = beats.iter().copied().filter(|&t| t >= c.start && t + d <= c.end()).collect();
                if hits.is_empty() {
                    continue;
                }
                let cleaned = strip(c, &old, None);
                let own = |pr: &Prop| cleaned.get(pr).or_else(|| c.keyframes.get(pr)).is_some_and(|ks| !ks.is_empty());
                if let Some((pr, _)) = props.iter().find(|(pr, _)| own(pr)) {
                    skipped.push(format!("「{}」（已经有自己的{}关键帧）", display_name(c), prop_key(*pr)));
                    continue;
                }
                let src = src_key(c);
                for (pr, peak) in &props {
                    let mut k = c.clone();
                    let base = pr.slot(&mut k).map_or(0.0, |v| *v);
                    let top = peak(base, short);
                    let mut keys: Vec<Keyframe> = Vec::new();
                    let mut last = Us::MIN;
                    for &t in &hits {
                        let mut put = |at: Us, value: f64| {
                            keys.push(Keyframe { at: c.moment_at(at), value, ease: yunxin_core::Ease::Linear });
                        };
                        if t - frame >= c.start && t - frame > last {
                            put(t - frame, base);
                        }
                        put(t, top);
                        put(t + d / 3, base + (top - base) * 0.45);
                        put(t + d, base);
                        last = t + d;
                    }
                    keys.sort_by_key(|k| k.at);
                    keys.dedup_by_key(|k| k.at);
                    added.extend(keys.iter().map(|k| Rec { src: src.clone(), fx: fx.into(), prop: *pr, at: k.at, value: k.value }));
                    ops.push(set_keys(&c.id, *pr, &keys));
                }
                ops.extend(cleaned.iter().filter(|(pr, _)| !props.iter().any(|(q, _)| q == *pr)).map(|(pr, ks)| set_keys(&c.id, *pr, ks)));
                n += hits.len();
                done.push(c.id.clone());
            }
            if n == 0 {
                return Err(oops(if skipped.is_empty() { format!("选中的画面时间段里没有拍点（音乐在 {}–{} 秒）", s1(g.all[0]), s1(g.end)) } else { format!("都没加：{}", skipped.join("、")) }));
            }
            if n > 300 {
                return Err(oops(format!("一共 {n} 个拍点，太多了，改成每 2 拍或每 4 拍一次")));
            }
            let live = self.keep_live(&ops, old.into_iter().chain(added).collect())?;
            ops.push(live);
            lines.push(format!("在 {} 段画面的拍点上加了「{title}」，共 {n} 次（每 {} 拍一次）", done.len(), g.every));
            if !skipped.is_empty() {
                lines.push(format!("没加的：{}", skipped.join("、")));
            }
            (n, done)
        } else {
            let e = effect.expect("特效");
            let spans: Vec<(Us, Us)> = if list.is_empty() { vec![(0, yunxin_core::duration(p))] } else { list.iter().map(|(_, c)| (c.start, c.end())).collect() };
            let hits: Vec<Us> = beats.iter().copied().filter(|&t| spans.iter().any(|&(a, b)| t >= a && t < b)).collect();
            if hits.is_empty() {
                return Err(oops(format!("这段时间里没有拍点（音乐在 {}–{} 秒）", s1(g.all[0]), s1(g.end))));
            }
            if hits.len() > 300 {
                return Err(oops(format!("一共 {} 个拍点，太多了，改成每 2 拍或每 4 拍一次", hits.len())));
            }
            let name = format!("卡点：{}", e.name);
            let tid = match p.tracks.iter().find(|t| t.kind == TrackKind::Effect && t.name == name && !t.locked) {
                Some(t) => {
                    let old: Vec<Id> = t.clips.iter().filter(|c| c.name.starts_with(MARK)).map(|c| c.id.clone()).collect();
                    if !old.is_empty() {
                        ops.push(Op::Delete { clips: old, ripple: false });
                    }
                    t.id.clone()
                }
                None => {
                    let mut n = p.next_id + 1;
                    while p.id_taken(&format!("beatfx{n}")) {
                        n += 1;
                    }
                    let id = Id(format!("beatfx{n}"));
                    ops.push(Op::AddTrack { kind: TrackKind::Effect, at: None, name: name.clone(), id: Some(id.clone()) });
                    id
                }
            };
            for (i, &t) in hits.iter().enumerate() {
                let len = hits.get(i + 1).map_or(350_000, |&n| (n - t).min(350_000));
                let src = Source::Effect { name: e.id.into(), params: BTreeMap::new() };
                ops.push(Op::AddClip { track: tid.clone(), clip: Clip { name: format!("{MARK}{}", e.name), ..Clip::new(Id::default(), src, t, 0, len) } });
            }
            lines.push(format!("在 {} 个拍点上加了「{}」（特效轨「{name}」，每 {} 拍一次）", hits.len(), e.name, g.every));
            (hits.len(), vec![])
        };
        self.apply(&ops, "卡点特效")?;
        Ok(Reply::new(lines, json!({ "fx": fx, "count": count, "clips": touched, "every": g.every })))
    }

    fn beat_fx_off(&mut self, input: &Value, fx: Option<&str>) -> Result<Reply> {
        let given = picked(input);
        let keyed = fx.is_some_and(|f| pulse_def(f).is_some());
        let name = match fx.filter(|_| !keyed) {
            Some(f) => Some(yunxin_render_fx::effects::find(f).map(|e| format!("卡点：{}", e.name)).ok_or_else(|| oops(format!("没有这个卡点特效：{f}")))?),
            None => None,
        };
        let (mut ops, n) = self.unpulse((!given.is_empty()).then_some(&given[..]), fx);
        let p = self.project();
        let mut gone = 0;
        if given.is_empty() && !keyed {
            for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Effect && t.name.starts_with("卡点：") && !t.locked && name.as_ref().is_none_or(|n| &t.name == n)) {
                let ours: Vec<Id> = t.clips.iter().filter(|c| c.name.starts_with(MARK)).map(|c| c.id.clone()).collect();
                gone += ours.len();
                if ours.len() == t.clips.len() {
                    ops.push(Op::RemoveTrack { track: t.id.clone() });
                } else if !ours.is_empty() {
                    ops.push(Op::Delete { clips: ours, ripple: false });
                }
            }
        }
        if ops.is_empty() {
            return Err(oops("没有找到卡点特效"));
        }
        if n > 0 {
            let live = self.keep_live(&ops, recs(p))?;
            ops.push(live);
        }
        self.apply(&ops, "去掉卡点特效")?;
        Ok(Reply::new(vec![format!("卡点特效去掉了（{n} 段画面上的，特效轨上 {gone} 个）")], json!({ "clips": n, "effects": gone })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(all: Vec<Us>, every: usize) -> Grid {
        Grid { end: *all.last().unwrap(), all, k0: 0, every, period: 500_000.0, marks: false }
    }

    #[test]
    fn 刀口落在拍上_不够长的少占几拍() {
        let g = grid((0..8).map(|k| 300_000 + k * 500_000).collect(), 4);
        assert_eq!(g.at(g.next_cut(300_000)), 2_300_000);
        assert_eq!(g.at(g.next_cut(0)), 2_300_000);
        assert_eq!(g.at(9), 300_000 + 9 * 500_000);
        assert_eq!(g.last_within(300_000, 1_200_000).map(|k| g.at(k)), Some(1_300_000));
        assert_eq!(g.last_within(300_000, 200_000), None);
    }
}
