
use crate::css::{self, Decl};
use crate::film::{self, CaptionRef, ClipKind, Film, FilmClip, FilmTrack};
use crate::report::{Level, Report};
use crate::style::{self, Base, TimeMap};
use crate::vtt;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use yunxin_core::keyframe::{Ease, Keyframe, Prop};
use yunxin_core::model::*;
use yunxin_core::time::{secs, Fps};

mod make;
mod timelines;

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub draft_dir: PathBuf,
    pub out_dir: PathBuf,
    pub absolute: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub duration: Option<f64>,
    pub size: Option<(f64, f64)>,
}

pub type Prober<'a> = dyn FnMut(&Path) -> Option<MediaInfo> + 'a;


pub fn ffprobe(path: &Path) -> Option<MediaInfo> {
    let out = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let num = |x: &serde_json::Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| x.as_f64());
    let duration = v.pointer("/format/duration").and_then(num);
    let size = v["streams"].as_array().and_then(|s| {
        s.iter().find(|x| x["codec_type"] == "video" && x["disposition"]["attached_pic"] != 1).and_then(|x| {
            let (w, h) = (x["width"].as_f64()?, x["height"].as_f64()?);
            let rot = x["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64())).or_else(|| x["tags"]["rotate"].as_str().and_then(|r| r.parse().ok())).unwrap_or(0.0);
            Some(if (rot.abs() as i64 % 180) == 90 { (h, w) } else { (w, h) })
        })
    });
    Some(MediaInfo { duration, size })
}

fn old_settings(draft_dir: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(draft_dir.join(".openfilm/settings.json")).ok()?).ok()
}

pub fn old_motion_blur(draft_dir: &Path) -> Option<MotionBlur> {
    let m = &old_settings(draft_dir)?["motionBlur"];
    if m["enabled"].as_bool() != Some(true) {
        return None;
    }
    let samples = m["samples"].as_u64().filter(|s| (2..=64).contains(s))? as u32;
    let shutter = m["shutter"].as_f64().filter(|s| (0.0..=1.0).contains(s))?;
    Some(MotionBlur { samples, shutter })
}

pub fn old_fps(draft_dir: &Path) -> Option<(f64, Fps)> {
    const RATES: [(f64, u32, u32); 10] = [
        (23.976, 24000, 1001),
        (24.0, 24, 1),
        (25.0, 25, 1),
        (29.97, 30000, 1001),
        (30.0, 30, 1),
        (48.0, 48, 1),
        (50.0, 50, 1),
        (59.94, 60000, 1001),
        (60.0, 60, 1),
        (120.0, 120, 1),
    ];
    let v = old_settings(draft_dir)?["fps"].as_f64()?;
    RATES.iter().find(|r| (r.0 - v).abs() < 0.01).map(|r| (r.0, Fps::new(r.1, r.2)))
}

pub struct Imported {
    pub project: Project,
    pub report: Report,
}

pub fn import_draft(opts: &Options) -> Result<Imported, String> {
    let file = opts.draft_dir.join("film.html");
    let html = std::fs::read_to_string(&file).map_err(|e| format!("读不了 {}：{e}", file.display()))?;
    let film = film::parse_film(&html);
    Ok(convert(&film, opts, &mut ffprobe))
}

enum Bucket {
    Video,
    Text,
    Audio,
}

struct Cx<'a> {
    film: &'a Film,
    opts: &'a Options,
    rep: Report,
    next: u64,
    probe: &'a mut (dyn FnMut(&Path) -> Option<MediaInfo> + 'a),
    cache: HashMap<String, Option<MediaInfo>>,
    markers: Vec<Marker>,
    leftover: BTreeMap<String, BTreeMap<String, String>>,
    links: HashMap<String, Id>,
    stage: (f64, f64),
}

const TEXT_LIB: &str = "saved/openfilm/text-";

fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn real_dir(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).or_else(|_| std::path::absolute(p)).unwrap_or_else(|_| p.to_path_buf())
}

impl Cx<'_> {
    fn id(&mut self, prefix: &str) -> Id {
        let id = Id(format!("{prefix}{}", self.next));
        self.next += 1;
        id
    }

    fn asset(&self, src: &str) -> String {
        if src.starts_with("http") {
            return src.to_string();
        }
        let dir = real_dir(&self.opts.draft_dir);
        if !self.opts.absolute && real_dir(&self.opts.out_dir) == dir {
            return src.to_string();
        }
        lexical(&dir.join(src)).display().to_string()
    }

    fn media(&mut self, src: &str) -> Option<MediaInfo> {
        if let Some(m) = self.cache.get(src) {
            return *m;
        }
        let p = self.opts.draft_dir.join(src);
        let m = (self.probe)(&p);
        self.cache.insert(src.to_string(), m);
        m
    }

    fn convert_clip(&mut self, fc: &FilmClip) -> Option<(Bucket, Clip)> {
        let who = format!("片段「{}」", fc.id);
        let who = who.as_str();
        let (style, complex) = film::computed_style(self.film, fc);
        for sel in complex {
            self.rep.add(Level::丢失, "样式表", format!("选择器「{sel}」太复杂，没法套到片段上，没带过来"));
        }
        let exists = self.opts.draft_dir.join(&fc.src).exists();
        if !exists && !fc.src.starts_with("http") {
            self.rep.add(Level::说明, who, format!("素材 {} 在草稿文件夹里找不到，路径照搬，导出前要补上", fc.src));
        }
        let info = self.media(&fc.src);
        let is_text = fc.kind == ClipKind::Page && fc.src.contains(TEXT_LIB);

        let (src_in, src_out, dur_known): (f64, f64, Option<f64>) = match fc.kind {
            ClipKind::Video | ClipKind::Audio => {
                let d = info.and_then(|m| m.duration).filter(|d| d.is_finite() && *d >= 0.0);
                let Some(mut out) = fc.t_out.or(d) else {
                    self.rep.add(Level::丢失, who, "没写出点，素材又读不到长度，整个片段没导入");
                    return None;
                };
                if let Some(limit) = d.filter(|&limit| out > limit) {
                    self.rep.add(Level::近似, who, format!("出点 {out} 秒超过素材长度，截到 {limit} 秒"));
                    out = limit;
                }
                let start = fc.t_in.max(0.0);
                if start != fc.t_in {
                    self.rep.add(Level::近似, who, format!("入点 {} 秒无效，改成 0 秒", fc.t_in));
                }
                (start, out, d)
            }
            ClipKind::Image => {
                let len = fc.t_out.unwrap_or_else(|| {
                    self.rep.add(Level::近似, who, "图片没写停留多久，按 5 秒算");
                    5.0
                });
                (0.0, len, None)
            }
            ClipKind::Page => {
                let page_dur = || {
                    let t = std::fs::read_to_string(self.opts.draft_dir.join(&fc.src)).ok()?;
                    let i = t.find("duration")?;
                    let n: String = t[i + 8..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
                    n.parse::<f64>().ok()
                };
                let Some(out) = fc.t_out.or_else(page_dur) else {
                    self.rep.add(Level::丢失, who, "网页片段没写时长，网页里也读不到，整个片段没导入");
                    return None;
                };
                (fc.t_in, out, None)
            }
        };
        if !src_out.is_finite() || src_out - src_in < 0.001 {
            self.rep.add(Level::丢失, who, format!("入点 {src_in} 秒不早于出点 {src_out} 秒，整个片段没导入"));
            return None;
        }
        let speed = if fc.kind == ClipKind::Image { 1.0 } else { fc.speed.clamp(0.1, 100.0) };
        if fc.kind != ClipKind::Image && (fc.speed - speed).abs() > 1e-9 {
            self.rep.add(Level::近似, who, format!("倍速 {} 超出 0.1–100，改成 {speed}", fc.speed));
        }
        let len = (src_out - src_in) / speed;
        let tm = TimeMap { src_in, src_out, speed, reverse: fc.reverse && fc.kind == ClipKind::Video, len };
        if fc.reverse && fc.kind != ClipKind::Video {
            self.rep.add(Level::近似, who, "倒放只对视频有意义，忽略");
        }

        let visual_kind = fc.kind != ClipKind::Audio;
        let media_size = info.and_then(|m| m.size);
        let (mut visual, mut crop) = (Visual::default(), Crop::default());
        if visual_kind {
            let placed = style::placement(&style, self.stage, media_size, fc.kind == ClipKind::Page, who, &mut self.rep);
            let (v, c) = style::look(&style, &placed, self.stage, who, &mut self.rep);
            visual = v;
            crate::grade::carry(&style, &self.opts.draft_dir, &mut visual, who, &mut self.rep);
            visual.lut = visual.lut.take().map(|l| self.asset(&l));
            crop = c;
            if !exists || (media_size.is_none() && matches!(fc.kind, ClipKind::Video | ClipKind::Image)) {
                self.rep.add(Level::近似, who, "读不到素材画面大小，位置和缩放按素材跟舞台同比例估算");
            }
        } else if !style.is_empty() {
            self.rep.add(Level::说明, who, "声音片段上的样式没有用，忽略");
        }
        visual.crop = crop;
        let base = Base {
            x: visual.transform.x,
            y: visual.transform.y,
            sx: visual.transform.scale_x,
            sy: visual.transform.scale_y,
            rot: visual.transform.rotation,
            opacity: visual.opacity,
            adjust: visual.adjust.clone(),
        };
        let mut keyframes = if visual_kind { style::motion_keys(&style, &self.film.sheet, &base, &tm, self.stage, who, &mut self.rep) } else { BTreeMap::new() };
        for k in keyframes.values_mut() {
            k.retain(|kf| kf.value.is_finite());
        }
        for p in [Prop::ScaleX, Prop::ScaleY] {
            if let Some(ks) = keyframes.get_mut(&p) {
                if ks.iter().any(|k| k.value <= 0.0) {
                    self.rep.add(Level::近似, who, "动画里有负的或 0 的缩放（翻转），新版缩放要大于 0，改成 0.01，翻转要自己用镜像");
                    ks.iter_mut().for_each(|k| k.value = k.value.max(0.01));
                }
            }
        }

        let mut audio = AudioProps { volume: fc.volume.clamp(0.0, 10.0), ..AudioProps::default() };
        let has_sound = matches!(fc.kind, ClipKind::Video | ClipKind::Audio);
        if has_sound {
            if let Some((a, b)) = fc.own.fade {
                audio.fade_in = secs(a);
                audio.fade_out = secs(b);
            }
            if !fc.own.volume.is_empty() {
                let ks = self.volume_keys(&fc.own.volume, audio.volume, who);
                keyframes.insert(Prop::Volume, ks);
            }
        } else if !fc.own.volume.is_empty() {
            self.rep.add(Level::丢失, who, "图片/网页片段没有声音，音量点没带过来");
        }
        if visual_kind {
            if let Some((a, b)) = fc.own.fade {
                if let std::collections::btree_map::Entry::Occupied(_) = keyframes.entry(Prop::Opacity) {
                    self.rep.add(Level::近似, who, "淡入淡出跟画面透明度动画同时有，淡入淡出只做在声音上，画面上的没带过来");
                } else if a > 0.0 || b > 0.0 {
                    let mut ks = Vec::new();
                    let o = visual.opacity;
                    if a > 0.0 {
                        ks.push((0.0, 0.0));
                        ks.push((a.min(len), o));
                    }
                    if b > 0.0 {
                        ks.push(((len - b).max(a.min(len)), o));
                        ks.push((len, 0.0));
                    }
                    let mut v: Vec<Keyframe> = ks.into_iter().map(|(t, val)| Keyframe { at: secs(tm.src(t)), value: val, ease: Ease::Linear }).collect();
                    v.sort_by_key(|k| k.at);
                    v.dedup_by_key(|k| k.at);
                    if v.len() >= 2 {
                        keyframes.insert(Prop::Opacity, v);
                    }
                }
            }
        }

        let mut path = self.asset(&fc.src);
        let mut name = fc.attrs.get("data-name").cloned().unwrap_or_else(|| fc.id.clone());
        let mut nest = None;
        let mut source = match fc.kind {
            ClipKind::Video => Source::Video { path: path.clone(), duration: dur_known.map(secs) },
            ClipKind::Audio => {
                if let Some(orig) = fc.attrs.get("data-yx-src") {
                    match fc.attrs.get("data-yx-mode").map(String::as_str) {
                        Some("denoise") => {
                            audio.denoise = true;
                            path = self.asset(orig);
                        }
                        Some("enhance") => {
                            audio.voice = Some("enhance".into());
                            path = self.asset(orig);
                        }
                        Some(m) => self.rep.add(Level::说明, who, format!("「{m}」处理（人声分离）已经做成文件，按普通声音带过来，原声在 {orig}")),
                        None => {}
                    }
                }
                Source::Audio { path: path.clone(), duration: dur_known.map(secs), stream: fc.stream.map(|n| n.saturating_sub(1)) }
            }
            ClipKind::Image => Source::Image { path: path.clone() },
            ClipKind::Page if is_text => match self.text_clip(fc, who) {
                Some(t) => Source::Text(Box::new(t)),
                None => return self.page_lost(fc, len),
            },
            ClipKind::Page => match self.nested_timeline(&fc.src) {
                Some(key) => {
                    nest = Some(Id(format!("{}{key}", timelines::TAG)));
                    Source::Compound { tracks: Vec::new() }
                }
                None => return self.page_lost(fc, len),
            },
        };
        if let Some(r) = style::glow_radius(&style) {
            match &mut source {
                Source::Text(t) => {
                    let blur = r / t.style.size.max(1.0);
                    t.style.shadows.push(Shadow { color: Color([255, 255, 255, 0xD9]), x: 0.0, y: 0.0, blur });
                }
                _ => self.rep.add(Level::近似, who, "外沿白光没带过来"),
            }
        }
        if fc.attrs.contains_key("data-yx-raw") {
            self.rep.add(Level::丢失, who, "这是打码后的片段，原片（data-yx-raw）和打码范围（data-yx-mask）没带过来，现在用的是打码后的文件");
        }
        if fc.attrs.contains_key("data-yx-duck") || fc.attrs.contains_key("data-yx-auto") {
            self.rep.add(Level::近似, who, "配乐「自动压低」的标记没带过来，压低后的音量曲线已按现在的样子带过来，之后不会再随人声自动变，需要的话重新跑一次");
        }
        if fc.disabled && has_sound {
            self.rep.add(Level::说明, who, "已停用");
        }
        if let Some(b) = fc.attrs.get("data-yx-beats") {
            let start = fc.at;
            let mut n = 0;
            for t in b.split(',').filter_map(css::number) {
                let local = if tm.reverse { src_out - t } else { t - src_in } / speed;
                if (0.0..=len).contains(&local) {
                    let id = self.id("m");
                    self.markers.push(Marker { id, at: secs(start + local), label: "踩点".into(), color: None });
                    n += 1;
                }
            }
            self.rep.add(Level::说明, who, format!("{n} 个踩点变成了时间线标记（标记在时间线上，不再跟着片段走）"));
        }
        let link = fc.attrs.get("data-link").map(|l| {
            if let Some(id) = self.links.get(l) {
                return id.clone();
            }
            let id = self.id("g");
            self.links.insert(l.clone(), id.clone());
            id
        });
        let mut left = BTreeMap::new();
        for (k, v) in &fc.attrs {
            let used = matches!(k.as_str(), "data-name" | "data-link" | "data-yx-beats") || (matches!(k.as_str(), "data-yx-mode" | "data-yx-src") && (audio.denoise || audio.voice.is_some()));
            if used {
                continue;
            }
            left.insert(k.clone(), v.clone());
        }
        if !left.is_empty() {
            let names: Vec<&str> = left.keys().map(String::as_str).collect();
            self.rep.add(Level::说明, who, format!("现版的附加属性 {} 没有对应功能，原样存进草稿 meta.migrate_leftover", names.join("、")));
            self.leftover.insert(fc.id.clone(), left);
        }
        if !fc.page_overrides.is_empty() && fc.kind != ClipKind::Page {
            self.rep.add(Level::丢失, who, "带选择器（at）的 overrides 只对网页片段有意义，没带过来");
        }
        if name.is_empty() {
            name = fc.id.clone();
        }
        let clip = Clip {
            id: self.id("c"),
            name,
            source,
            start: secs(fc.at),
            src_in: secs(src_in),
            src_out: secs(src_out),
            speed: if matches!(fc.kind, ClipKind::Image) || speed == 1.0 { Speed::default() } else { Speed::Constant(speed) },
            reverse: tm.reverse,
            disabled: fc.disabled,
            link,
            visual,
            audio,
            keyframes,
            transition: None,
            timeline: nest,
            ..Default::default()
        };
        let bucket = match (&clip.source, fc.kind) {
            (Source::Text(_), _) => Bucket::Text,
            (_, ClipKind::Audio) => Bucket::Audio,
            _ => Bucket::Video,
        };
        Some((bucket, clip))
    }

    fn volume_keys(&mut self, pts: &[film::VolPoint], base: f64, who: &str) -> Vec<Keyframe> {
        let ease_of = |e: &Option<String>| match e.as_deref() {
            Some("ease-in") => Ease::EaseIn,
            Some("ease-out") => Ease::EaseOut,
            Some("ease-in-out") => Ease::EaseInOut,
            _ => Ease::Linear,
        };
        let mut out: Vec<Keyframe> = Vec::new();
        for (i, p) in pts.iter().enumerate() {
            let e = ease_of(&p.ease);
            out.push(Keyframe { at: secs(p.t), value: (base * p.v).clamp(0.0, 10.0), ease: e });
            let _ = i;
        }
        out.sort_by_key(|k| k.at);
        out.dedup_by_key(|k| k.at);
        if pts.iter().any(|p| p.ease.is_some()) {
            self.rep.add(Level::说明, who, "音量点的缓动（ease-in 等）按原名带过来，新版在立方根空间上应用，跟现版一致");
        }
        out
    }

    fn text_clip(&mut self, fc: &FilmClip, who: &str) -> Option<TextContent> {
        let e = fc.page_overrides.iter().find(|e| e.get("text").is_some())?;
        let text = e["text"].as_str()?.to_string();
        let mut st = TextStyle::default();
        if let Some(o) = e.get("style").and_then(|s| s.as_object()) {
            for (k, v) in o {
                let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                match k.as_str() {
                    "color" => match css::parse_color(&s) {
                        Some(c) => st.fill = Paint::Solid(Color(c)),
                        None => self.rep.add(Level::丢失, who, format!("文字颜色 {s} 读不懂")),
                    },
                    "fontSize" => match css::parse_len(&s, self.stage).or_else(|| css::number(&s)).filter(|px| *px > 0.0) {
                        Some(px) => st.size = px,
                        None => self.rep.add(Level::近似, who, format!("字号 {s} 不是像素，用默认字号")),
                    },
                    "fontWeight" => st.weight = s.parse::<u16>().unwrap_or(if s == "bold" { 700 } else { 400 }).clamp(100, 900),
                    "fontFamily" => st.font = s.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string(),
                    other => self.rep.add(Level::丢失, who, format!("文字样式 {other} 没带过来")),
                }
            }
        }
        if fc.page_overrides.len() > 1 || e.get("runs").is_some() || e.get("split").is_some() {
            self.rep.add(Level::丢失, who, "文字里的分段样式（runs）、逐字动画（split）、其它位置调整没带过来，只带了文字、颜色、字号、字体");
        }
        Some(TextContent { text, style: st, word_art: None, ..Default::default() })
    }

    fn page_lost(&mut self, fc: &FilmClip, len: f64) -> Option<(Bucket, Clip)> {
        let num = |x: f64| {
            let t = format!("{:.1}", (x * 10.0).round() / 10.0);
            t.strip_suffix(".0").map(str::to_string).unwrap_or(t)
        };
        let name = if fc.id.is_empty() {
            Path::new(&fc.src).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            fc.id.clone()
        };
        let what = if fc.src.ends_with("film.html") { "嵌套的子草稿" } else { "网页页面" };
        self.rep.add(Level::丢失, "", format!("没带过来：{what}『{name}』（第 {} 秒起，长 {} 秒）", num(fc.at), num(len)));
        None
    }
}

fn main_track(tracks: &[FilmTrack]) -> Option<usize> {
    let all = |t: &FilmTrack, f: &dyn Fn(&FilmClip) -> bool| !t.clips.is_empty() && t.clips.iter().all(f);
    let picture = |t: &FilmTrack| t.captions.is_none() && !all(t, &|c| c.kind == ClipKind::Audio || c.src.contains(TEXT_LIB));
    let under = |c: &FilmClip| c.attrs.contains_key("data-yx-fill") || (c.attrs.contains_key("data-yx-make") && c.kind == ClipKind::Video);
    tracks
        .iter()
        .position(|t| t.attrs.get("data-role").is_some_and(|r| r == "main") && picture(t))
        .or_else(|| tracks.iter().rposition(|t| picture(t) && !all(t, &under)))
        .or_else(|| tracks.iter().rposition(picture))
}

fn place(tracks: &mut Vec<Track>, kind: TrackKind, mk: &mut dyn FnMut() -> Track, mut clip: Clip) -> bool {
    let mut overlapped = false;
    for t in tracks.iter_mut().filter(|t| t.kind == kind) {
        if let Some(last) = t.clips.last() {
            let end = last.end();
            if clip.start < end && end - clip.start <= 1500 {
                clip.start = end;
            }
            if clip.start < end {
                overlapped = true;
                continue;
            }
        }
        t.clips.push(clip);
        return overlapped;
    }
    let mut t = mk();
    t.clips.push(clip);
    let existed = tracks.iter().any(|x| x.kind == kind);
    tracks.push(t);
    existed
}

fn caption_track(cx: &mut Cx, cr: &CaptionRef, ft: &FilmTrack, track_id: Id) -> Option<Track> {
    let who = format!("字幕轨「{}」", if cr.label.is_empty() { &cr.src } else { &cr.label });
    let file = cx.opts.draft_dir.join(&cr.src);
    let Ok(text) = std::fs::read_to_string(&file) else {
        cx.rep.add(Level::丢失, &who, format!("字幕文件 {} 读不了，这条字幕轨没导入", cr.src));
        return None;
    };
    let v = vtt::parse(&text);
    for p in &v.problems {
        cx.rep.add(Level::丢失, &who, p.clone());
    }
    let mut t = Track::new(track_id, TrackKind::Caption);
    t.name = cr.label.clone();
    t.hidden = ft.hidden;
    t.locked = ft.locked;
    t.muted = ft.muted;
    let (sw, sh) = cx.stage;
    let sheet = css::parse_sheet(&v.style);
    let mut cs = CaptionStyle::default();
    cs.text.strokes.clear();
    for r in &sheet.rules {
        let sel = r.selector.replace(' ', "");
        if sel == "::cue" {
            apply_cue_style(&r.decls, &mut cs.text, (sw, sh), &who, &mut cx.rep);
        } else if sel == "::cue(:past)" {
            if let Some(c) = css::last(&r.decls, "color").and_then(css::parse_color) {
                cs.highlight = Some(Color(c));
            }
        } else {
            cx.rep.add(Level::丢失, &who, format!("字幕样式选择器 {} 新版没有对应（只认 ::cue 和 ::cue(:past)），没带过来", r.selector));
        }
    }
    for u in &sheet.unsupported {
        cx.rep.add(Level::丢失, &who, u.clone());
    }
    if !sheet.keyframes.is_empty() {
        cx.rep.add(Level::丢失, &who, "字幕样式里的 @keyframes 动画没带过来");
    }
    let first = v.cues.first();
    let region = first.and_then(|c| c.settings.get("region")).and_then(|id| v.regions.iter().find(|r| &r.id == id));
    let pct = |s: Option<&String>, i: usize| s.and_then(|x| x.split(',').nth(i)).and_then(|x| css::parse_num_pct(x.trim()));
    let y_frac = match region {
        Some(r) => {
            let anchor_y = pct(r.settings.get("regionanchor"), 1).unwrap_or(0.0);
            let view_y = pct(r.settings.get("viewportanchor"), 1).unwrap_or(0.0);
            let lines = r.settings.get("lines").and_then(|l| l.parse::<f64>().ok()).unwrap_or(3.0);
            let h = lines * cs.text.size * 1.4 / sh;
            Some(view_y + (1.0 - anchor_y) * h - 0.5 * cs.text.size * 1.4 / sh)
        }
        None => first.and_then(|c| c.settings.get("line")).and_then(|l| css::parse_num_pct(l)).map(|l| l.clamp(0.0, 1.0)),
    };
    if let Some(y) = y_frac {
        cs.transform.y = (y - 0.5) * sh;
        cx.rep.add(Level::近似, &who, "字幕位置按区域锚点估算成相对舞台中心的偏移，可能差几个像素");
    } else {
        cs.transform.y = 0.34 * sh;
        cx.rep.add(Level::近似, &who, "字幕没写位置，放在画面下方三分之一处");
    }
    let odd = v.cues.iter().filter(|c| c.settings.get("region") != first.and_then(|f| f.settings.get("region")) || c.settings.get("line") != first.and_then(|f| f.settings.get("line"))).count();
    if odd > 0 {
        cx.rep.add(Level::丢失, &who, format!("{odd} 条字幕的位置跟第一条不一样，新版字幕位置整轨共用，这些没单独保留"));
    }
    if v.cues.iter().any(|c| c.settings.get("align").is_some_and(|a| a != "center")) {
        cx.rep.add(Level::丢失, &who, "有字幕不是居中对齐，新版整轨统一居中，没单独保留");
    }
    if v.cues.iter().any(|c| c.styled) {
        cx.rep.add(Level::丢失, &who, "有字幕里带 <c>、<v>、<b> 之类的局部样式标记，文字带过来了，局部样式没有");
    }
    t.caption_style = Some(cs);
    for c in &v.cues {
        let (start, end) = (secs(c.start), secs(c.end));
        if end <= start {
            cx.rep.add(Level::丢失, &who, format!("字幕「{}」结束不晚于开始，没导入", c.text));
            continue;
        }
        let words = c
            .words
            .iter()
            .enumerate()
            .map(|(i, (s, w))| WordTime { text: w.clone(), start: (secs(*s) - start).max(0), end: (c.words.get(i + 1).map_or(end, |n| secs(n.0)) - start).max(0) })
            .collect();
        let clip = Clip {
            id: cx.id("c"),
            name: c.id.clone(),
            source: Source::Cue(CueContent { text: c.text.clone(), words, second: None }),
            start,
            src_in: 0,
            src_out: end - start,
            speed: Speed::default(),
            reverse: false,
            disabled: false,
            link: None,
            visual: Visual::default(),
            audio: AudioProps::default(),
            keyframes: BTreeMap::new(),
            transition: None,
            ..Default::default()
        };
        let mut clip = clip;
        if let Some(l) = t.clips.last() {
            if clip.start < l.end() {
                clip.start = l.end();
                cx.rep.add(Level::近似, &who, "有字幕时间重叠，新版同一轨不能重叠，后一条往后推了一点");
                if clip.start >= clip.start + clip.src_len() {
                    continue;
                }
            }
        }
        cx.rep.clips += 1;
        t.clips.push(clip);
    }
    Some(t)
}

fn apply_cue_style(d: &[Decl], ts: &mut TextStyle, stage: (f64, f64), who: &str, rep: &mut Report) {
    let min = stage.0.min(stage.1);
    let size_of = |s: &str| -> Option<f64> {
        if let Some(v) = s.strip_suffix("cqmin") {
            return css::number(v).map(|n| n * min / 100.0).filter(|n| n.is_finite());
        }
        if let Some(v) = s.strip_suffix("cqw") {
            return css::number(v).map(|n| n * stage.0 / 100.0).filter(|n| n.is_finite());
        }
        css::parse_len(s, stage)
    };
    fn size_token(v: &str) -> Option<&str> {
        css::split_ws(v).into_iter().find(|t| t.starts_with(|c: char| c.is_ascii_digit() || c == '.') && t.contains(|c: char| c.is_alphabetic() || c == '%' || c == '/'))
    }
    for (k, v) in d {
        let sz = match k.as_str() {
            "font" => size_token(v).map(|t| t.split('/').next().unwrap_or(t).to_string()),
            "font-size" => Some(v.clone()),
            "color" => {
                if let Some(c) = css::parse_color(v) {
                    ts.fill = Paint::Solid(Color(c));
                }
                None
            }
            _ => None,
        };
        if let Some(sz) = sz {
            match size_of(&sz).filter(|px| *px > 0.0) {
                Some(px) => ts.size = px,
                None => rep.add(Level::丢失, who, format!("字幕字号 {sz} 换算不了（em、% 要看外面的字号），用默认字号")),
            }
        }
    }
    let size = ts.size.max(1.0);
    let em = |s: &str| s.strip_suffix("em").filter(|n| !n.ends_with('r')).and_then(css::number).or_else(|| size_of(s).map(|px| px / size));
    let line = |s: &str| css::parse_num_pct(s).or_else(|| em(s));
    let current = match &ts.fill {
        Paint::Solid(c) => *c,
        _ => Color::WHITE,
    };
    let set_line = |l: &str, ts: &mut TextStyle, rep: &mut Report| match line(l) {
        _ if l == "normal" => {}
        Some(x) if x > 0.0 => ts.line_height = x,
        _ => rep.add(Level::丢失, who, format!("字幕行高 {l} 换算不了，用默认行高")),
    };
    for (k, v) in d {
        match k.as_str() {
            "font" => {
                let toks = css::split_ws(v);
                for t in &toks {
                    if t.parse::<u32>().is_ok() {
                        ts.weight = t.parse::<u16>().unwrap_or(400).clamp(100, 900);
                    } else if *t == "bold" {
                        ts.weight = 700;
                    } else if *t == "italic" {
                        ts.italic = true;
                    }
                }
                if let Some(i) = toks.iter().position(|t| Some(*t) == size_token(v)) {
                    if let Some((_, lh)) = toks[i].split_once('/') {
                        set_line(lh, ts, rep);
                    }
                    let fam = toks[i + 1..].join(" ");
                    ts.font = fam.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string();
                }
            }
            "font-size" | "color" => {}
            "line-height" => set_line(v, ts, rep),
            "letter-spacing" if v == "normal" => ts.letter_spacing = 0.0,
            "letter-spacing" => match em(v) {
                Some(x) => ts.letter_spacing = x,
                None => rep.add(Level::丢失, who, format!("字幕字间距 {v} 换算不了，没带过来")),
            },
            "font-weight" => ts.weight = v.parse::<u16>().unwrap_or(if v == "bold" { 700 } else { 400 }).clamp(100, 900),
            "font-family" => ts.font = v.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string(),
            "background" | "background-color" => {
                if v != "none" && v != "transparent" {
                    match css::parse_color(v) {
                        Some(c) => ts.background = Some(TextBox { paint: Paint::Solid(Color([c[0], c[1], c[2], 255])), opacity: f64::from(c[3]) / 255.0, radius: 0.0, pad_x: 0.3, pad_y: 0.15 }),
                        None => rep.add(Level::丢失, who, format!("字幕背景 {v} 读不懂")),
                    }
                }
            }
            "-webkit-text-stroke" | "text-stroke" => {
                let toks = css::split_ws(v);
                let color = toks.iter().find_map(|t| css::parse_color(t)).map_or(current, Color);
                match toks.first().and_then(|t| em(t)) {
                    Some(w) if w > 0.0 => ts.strokes = vec![Stroke { color, width: w / 2.0 }],
                    Some(_) => ts.strokes.clear(),
                    None => rep.add(Level::丢失, who, format!("字幕描边 {v} 换算不了，没带过来")),
                }
            }
            "text-shadow" => {
                ts.shadows.clear();
                if v == "none" {
                    continue;
                }
                for layer in css::split_top(v, ',') {
                    let toks = css::split_ws(layer);
                    let color = toks.iter().find_map(|t| css::parse_color(t)).map_or(current, Color);
                    let lens: Vec<&str> = toks.iter().copied().filter(|t| css::parse_color(t).is_none() && !t.eq_ignore_ascii_case("currentcolor")).collect();
                    let nums: Vec<f64> = lens.iter().filter_map(|t| em(t)).collect();
                    if nums.len() >= 2 && nums.len() == lens.len() {
                        ts.shadows.push(Shadow { color, x: nums[0], y: nums[1], blur: nums.get(2).copied().unwrap_or(0.0) });
                    } else {
                        rep.add(Level::丢失, who, format!("字幕阴影 {layer} 换算不了，没带过来"));
                    }
                }
            }
            "paint-order" => {}
            other => rep.add(Level::丢失, who, format!("字幕样式 {other} 没带过来")),
        }
    }
}

pub fn convert<'a>(film: &'a Film, opts: &'a Options, probe: &'a mut (dyn FnMut(&Path) -> Option<MediaInfo> + 'a)) -> Imported {
    let mut imp = convert_one(film, opts, &mut *probe);
    timelines::carry(&mut imp, opts, probe);
    imp
}

fn convert_one<'a>(film: &'a Film, opts: &'a Options, probe: &'a mut (dyn FnMut(&Path) -> Option<MediaInfo> + 'a)) -> Imported {
    let stage = (film.stage.0 as f64, film.stage.1 as f64);
    let mut cx = Cx { film, opts, rep: Report::default(), next: 1, probe, cache: HashMap::new(), markers: Vec::new(), leftover: BTreeMap::new(), links: HashMap::new(), stage };
    for p in &film.problems {
        cx.rep.add(Level::丢失, "", p.clone());
    }
    for u in &film.sheet.unsupported {
        cx.rep.add(Level::丢失, "样式表", u.clone());
    }
    let main_idx = main_track(&film.tracks);
    let mut made = cx.make_pages();
    let mut tracks: Vec<Track> = Vec::new();
    let mut main_core: Option<usize> = None;
    for (fi, ft) in film.tracks.iter().enumerate().rev() {
        let name = ["data-name", "title", "id"].iter().find_map(|k| ft.attrs.get(*k)).cloned().unwrap_or_default();
        if let Some(cr) = &ft.captions {
            if let Some(t) = caption_track(&mut cx, cr, ft, Id(String::new())) {
                tracks.push(t);
            }
            if !ft.clips.is_empty() {
                cx.rep.add(Level::近似, &format!("轨道 {}", fi + 1), "字幕轨里还放了别的片段，现版不允许，它们照普通片段导入");
            }
        }
        let mut group: Vec<Track> = Vec::new();
        for (ci, fc) in ft.clips.iter().enumerate() {
            let produced = match made.remove(&(fi, ci)) {
                Some(v) => v,
                None => cx.convert_clip(fc).into_iter().collect(),
            };
            for (b, clip) in produced {
            let kind = match b {
                Bucket::Video => TrackKind::Video,
                Bucket::Text => TrackKind::Text,
                Bucket::Audio => TrackKind::Audio,
            };
            let mut mk = || {
                let mut t = Track::new(Id(String::new()), kind);
                t.name = name.clone();
                t.hidden = ft.hidden;
                t.muted = ft.muted;
                t.locked = ft.locked;
                t
            };
            let overlapped = place(&mut group, kind, &mut mk, clip);
            if overlapped {
                cx.rep.add(Level::近似, &format!("轨道 {}", fi + 1), "同一条轨道里有片段在时间上重叠，新版不允许，重叠的放到了新开的轨道上");
            }
            cx.rep.clips += 1;
            }
        }
        group.sort_by_key(|t| match t.kind {
            TrackKind::Audio => 0,
            TrackKind::Video => 1,
            _ => 2,
        });
        if Some(fi) == main_idx {
            if let Some(vt) = group.iter().position(|t| t.kind == TrackKind::Video) {
                main_core = Some(tracks.len() + vt);
            }
        }
        tracks.extend(group);
    }
    for (i, t) in tracks.iter_mut().enumerate() {
        t.id = Id(format!("t{}", i + 1));
        if t.name.is_empty() && !t.clips.is_empty() && t.clips.iter().all(|c| matches!(&c.source, Source::Template { template, .. } if template == "make:talk")) {
            t.name = "口播包装".into();
        }
    }
    let n_tracks = tracks.len();
    let next_id = cx.next.max(n_tracks as u64 + 1);
    let mut settings = EditSettings::default();
    match main_core {
        Some(i) => {
            tracks[i].main = true;
            let t = &tracks[i];
            let gapless = t.clips.first().is_none_or(|c| c.start == 0) && t.clips.windows(2).all(|w| (w[1].start - w[0].end()).abs() <= 1500);
            if !gapless {
                settings.magnet = false;
                cx.rep.add(Level::说明, "", "主轨上的片段之间有空隙（或不是从 0 秒开始），新版的「主轨磁吸」默认会把空隙补上，所以这个草稿把磁吸关了，保持原样");
            }
        }
        None => {
            let mut t = Track::new(Id(format!("t{}", n_tracks + 1)), TrackKind::Video);
            t.main = true;
            tracks.insert(0, t);
            for (i, t) in tracks.iter_mut().enumerate() {
                t.id = Id(format!("t{}", i + 1));
            }
            cx.rep.add(Level::说明, "", "草稿里没有画面轨，新建了一条空的主轨");
        }
    }
    let mut meta = BTreeMap::new();
    meta.insert("migrated_from".to_string(), "film.html".to_string());
    if !cx.leftover.is_empty() {
        meta.insert("migrate_leftover".into(), serde_json::to_string(&cx.leftover).unwrap_or_default());
    }
    cx.rep.tracks = tracks.len();
    let mut seen = std::collections::BTreeSet::new();
    for ft in &film.tracks {
        for c in &ft.clips {
            let vp = Path::new(&c.src).with_extension("vtt");
            if matches!(c.kind, ClipKind::Video | ClipKind::Audio) && seen.insert(vp.clone()) && opts.draft_dir.join(&vp).exists() {
                cx.rep.add(Level::丢失, &format!("素材 {}", c.src), format!("旁边的逐字稿 {} 没导入（口播模块重新识别或单独导入）", vp.display()));
            }
        }
    }
    let name = opts.draft_dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let fps = old_fps(&opts.draft_dir);
    #[allow(clippy::needless_update)]
    let project = Project {
        version: SCHEMA_VERSION,
        name,
        stage: Stage { width: film.stage.0, height: film.stage.1, fps: fps.map_or_else(Fps::default, |f| f.1), background: Background::default(), motion_blur: old_motion_blur(&opts.draft_dir), ..Default::default() },
        settings,
        tracks,
        markers: cx.markers,
        cover: None,
        meta,
        next_id,
        timelines: Vec::new(),
        fonts: Vec::new(),
    };
    let mut report = cx.rep;
    if fps.is_some() {
        report.add(Level::说明, "", "画布背景用黑色");
    } else {
        report.add(Level::说明, "", "现版草稿没定帧率（现版按第一段素材的帧率算），这里用 30 帧；画布背景用黑色");
    }
    Imported { project, report }
}
