
use crate::auto::Brain;
use crate::session::{io_err, oops, Reply, Session};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use yunxin_ai::cover::{plain, CoverAsk, Design};
use yunxin_core::{self as core, Clip, CoverBackground, CoverDesign, CoverLayer, Error, ErrorCode, Op, Project, Reporter, Result, Source, TrackKind, Us};
use yunxin_render_text::{core_style::text_style, layout::layout, presets::WORD_ART, Fit, FontLib};
use yunxin_vision::face::FaceDetector;

pub const DEFAULT: &str = "classic";

pub const PLATFORMS: [(&str, &str, u32, u32); 5] = [
    ("douyin", "抖音", 1080, 1920),
    ("kuaishou", "快手", 1080, 1920),
    ("channels", "视频号", 1080, 1920),
    ("xiaohongshu", "小红书", 1080, 1440),
    ("bilibili", "B站", 1920, 1080),
];

pub fn styles() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut v = vec![(DEFAULT, "经典", "白字黑边，放在画面上三分之一，字小一号")];
    v.extend(WORD_ART.iter().copied());
    v
}

pub fn has_style(id: &str) -> bool {
    styles().iter().any(|s| s.0 == id)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CoverText {
    pub title: String,
    pub sub: String,
    pub style: String,
}

impl CoverText {
    pub fn of(p: &Project) -> CoverText {
        let c = p.cover.clone().unwrap_or_default();
        CoverText { title: c.text.unwrap_or_default(), sub: c.sub.unwrap_or_default(), style: c.style.unwrap_or_default() }
    }
}

pub fn view_of(p: &Project, size: Option<(u32, u32)>) -> (f64, f64) {
    let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
    match size {
        Some((tw, th)) => {
            let k = (tw as f64 / sw).max(th as f64 / sh);
            (tw as f64 / k, th as f64 / k)
        }
        None => (sw, sh),
    }
}

struct Line {
    size: f64,
    weight: u16,
    y: f64,
}

pub fn fonts_of(dirs: &[PathBuf]) -> FontLib {
    let mut f = FontLib::new();
    f.load_system();
    for d in dirs.iter().filter(|d| d.is_dir()) {
        f.load_dir(d, true);
    }
    f
}

fn fit(fonts: &mut FontLib, text: &str, style: &core::TextStyle, art: Option<&str>, max: f64) -> f64 {
    let s = text_style(style, art, 1.0);
    let l = layout(fonts, text, &s, Fit::default());
    let edge = s.background.as_ref().map_or(0.0, |b| b.pad_x) + s.strokes.iter().map(|k| k.width).fold(0.0, f32::max);
    let w = l.width as f64 + 2.0 * edge as f64 * style.size;
    if w > max && w > 0.0 {
        style.size * max / w
    } else {
        style.size
    }
}

pub fn with_text(p: &Project, at: Us, t: &CoverText, view: (f64, f64), fonts: &mut FontLib) -> Result<Project> {
    let style = if t.style.is_empty() { DEFAULT } else { t.style.as_str() };
    if !has_style(style) {
        return Err(oops(format!("不认得封面样式 {style}，能选：{}", styles().iter().map(|s| s.0).collect::<Vec<_>>().join("、"))));
    }
    let mut p = p.clone();
    let (w, h) = (view.0.max(2.0), view.1.max(2.0));
    let short = w.min(h);
    let classic = style == DEFAULT;
    let (title, sub) = if classic {
        let t = Line { size: (short * 0.1).round(), weight: 900, y: -1.0 / 6.0 };
        let s_size = (short * 0.055).round();
        (t, Line { size: s_size, weight: 700, y: -1.0 / 6.0 + (0.65 * short * 0.1 + 0.75 * s_size) / h })
    } else {
        (Line { size: short * 0.26 * 0.62, weight: 900, y: 0.4 - 0.5 }, Line { size: short * 0.14 * 0.62, weight: 700, y: 0.6 - 0.5 })
    };
    let art = (!classic).then(|| style.to_string());
    for (id, text, line) in [("cover-title", t.title.trim(), title), ("cover-sub", t.sub.trim(), sub)] {
        if text.is_empty() {
            continue;
        }
        let mut s = core::TextStyle { size: line.size, weight: line.weight, ..Default::default() };
        if classic {
            s.strokes = vec![core::Stroke { color: core::Color::BLACK, width: 0.08 }];
        }
        s.size = fit(fonts, text, &s, art.as_deref(), w - 0.46 * line.size);
        let mut visual = core::Visual::default();
        visual.transform.y = line.y * h;
        let clip = Clip {
            id: core::Id(id.into()),
            source: Source::Text(Box::new(core::TextContent { text: text.into(), style: s, word_art: art.clone(), ..Default::default() })),
            start: at,
            src_in: 0,
            src_out: 1_000_000,
            visual,
            ..Default::default()
        };
        p.tracks.push(core::Track { id: core::Id(format!("{id}-track")), kind: TrackKind::Text, clips: vec![clip], ..Default::default() });
    }
    Ok(p)
}

pub fn export(p: &Project, dir: &Path, at: Us, t: &CoverText, out: &Path, font_dirs: &[PathBuf], size: Option<(u32, u32)>) -> Result<Vec<String>> {
    let total = core::duration(p);
    if total <= 0 {
        return Err(oops("草稿是空的，没有东西可导"));
    }
    let at = at.clamp(0, total - 1);
    let q = with_text(p, at, t, view_of(p, size), &mut fonts_of(font_dirs))?;
    let warnings = yunxin_export::export_cover_full(&q, dir, at, "", out, font_dirs, size).map_err(|e| Error::new(ErrorCode::Io, format!("封面没导出来：{e}")))?;
    let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
    let (tw, th) = size.unwrap_or((p.stage.width.max(2), p.stage.height.max(2)));
    let k = (tw as f64 / sw).max(th as f64 / sh);
    let cfg = crate::out::face_config();
    let checked = crate::out::StillGate::new(&q, dir, font_dirs, crate::out::FaceCheck::Auto(&cfg)).check_file(at, out, ((sw * k).round() as u32, (sh * k).round() as u32), &Reporter::silent());
    if let Err(e) = checked {
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    Ok(warnings)
}


#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub at: Us,
    pub score: f64,
    pub sharp: f64,
    pub light: f64,
    pub face: Option<f64>,
    pub why: String,
    #[serde(skip)]
    dots: Vec<f32>,
}

const LOOK: u32 = 480;
const SAME: f32 = 6.0;
const MOST: usize = 36;

fn luma(rgba: &[u8]) -> Vec<f32> {
    rgba.chunks_exact(4).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect()
}

fn sharpness(g: &[f32], w: usize, h: usize) -> f64 {
    let (mut s, mut s2, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            let v = (4.0 * g[i] - g[i - 1] - g[i + 1] - g[i - w] - g[i + w]) as f64;
            s += v;
            s2 += v * v;
            n += 1.0;
        }
    }
    if n == 0.0 {
        return 0.0;
    }
    s2 / n - (s / n).powi(2)
}

fn lightness(g: &[f32]) -> f64 {
    let n = g.len().max(1) as f64;
    let mean = g.iter().map(|v| *v as f64).sum::<f64>() / n / 255.0;
    let clipped = g.iter().filter(|v| **v < 8.0 || **v > 247.0).count() as f64 / n;
    ((1.0 - (mean - 0.45).abs() / 0.45).clamp(0.0, 1.0) * (1.0 - clipped)).clamp(0.0, 1.0)
}

pub fn frame_quality(src: &yunxin_media::Source, at: f64) -> yunxin_media::Result<(f64, f64, yunxin_media::Frame)> {
    let video = src.info().video.as_ref().ok_or_else(|| yunxin_media::MediaError::Parse("素材没有画面".into()))?;
    let (w, h) = video.fit_within(LOOK, LOOK);
    let frame = src.frame_at(at, &yunxin_media::FrameOpts::rgba(w, h))?;
    let g = luma(&frame.data);
    Ok((sharpness(&g, w as usize, h as usize).max(0.0), lightness(&g), frame))
}

fn dots(g: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(256);
    for gy in 0..16 {
        for gx in 0..16 {
            let (x0, x1, y0, y1) = (gx * w / 16, ((gx + 1) * w / 16).max(gx * w / 16 + 1), gy * h / 16, ((gy + 1) * h / 16).max(gy * h / 16 + 1));
            let mut s = 0.0;
            for y in y0..y1 {
                for x in x0..x1 {
                    s += g[y * w + x];
                }
            }
            out.push(s / ((x1 - x0) * (y1 - y0)) as f32);
        }
    }
    out
}

fn alike(a: &[f32], b: &[f32]) -> bool {
    !a.is_empty() && a.len() == b.len() && a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / (a.len() as f32) < SAME
}

fn face_score(det: &mut dyn FaceDetector, rgba: &[u8], w: usize, h: usize) -> f64 {
    let bgr = yunxin_vision::face::to_look(rgba, w, h, w, h);
    let sure = det.sure();
    let faces = det.detect(&bgr, w, h, false).unwrap_or_default();
    faces
        .iter()
        .filter(|f| f.conf >= sure)
        .map(|f| {
            let whole = f.x > 0.01 && f.y > 0.01 && f.x + f.w < 0.99 && f.y + f.h < 0.99;
            ((f.w * f.h).sqrt() / 0.3).min(1.0) * if whole { 1.0 } else { 0.5 }
        })
        .fold(0.0, f64::max)
}

fn moments(p: &Project) -> Vec<(Us, &Clip)> {
    let Some(main) = core::main_index(p) else { return vec![] };
    let mut v = Vec::new();
    for c in p.tracks[main].clips.iter().filter(|c| !c.disabled && !c.is_empty()) {
        let at = |u: f64| c.start + (c.len() as f64 * u) as Us;
        match &c.source {
            Source::Video { .. } if c.len() >= 1_500_000 => v.extend([0.2, 0.5, 0.8].map(|u| (at(u), c))),
            Source::Video { .. } | Source::Image { .. } | Source::Freeze { .. } => v.push((at(0.5), c)),
            Source::Template { template, params, .. } => {
                if let Ok((t, inst)) = yunxin_templates::source::resolve(template, params) {
                    v.push((c.start + ((t.cover * inst.beat * 1e6) as Us).clamp(0, c.len() - 1), c));
                }
            }
            _ => {}
        }
    }
    v.retain(|(t, _)| !core::layers_at(p, *t).iter().any(|l| l.transition.is_some()));
    if v.len() > MOST {
        let n = v.len();
        v = (0..MOST).map(|i| v[i * n / MOST]).collect();
    }
    v
}

impl Session {
    pub fn cover_frames(&self, n: usize, r: &Reporter) -> Result<Vec<Candidate>> {
        let p = self.project();
        let list = moments(p);
        let mut det = self.yunet().ok();
        let tools = self.tools()?;
        let mut opened: Vec<(String, yunxin_media::Source)> = Vec::new();
        let mut all: Vec<(Candidate, f64)> = Vec::new();
        for (i, (t, c)) in list.iter().enumerate() {
            r.check()?;
            r.report("挑封面帧", i as u64, list.len() as u64, &format!("看第 {:.1} 秒", core::to_secs(*t)));
            let Some(path) = c.source.path() else {
                all.push((Candidate { at: *t, score: 0.5, sharp: 0.0, light: 0.0, face: None, why: "模板自己的封面那一拍".into(), dots: vec![] }, -1.0));
                continue;
            };
            let src = match opened.iter().find(|o| o.0 == path) {
                Some(o) => o.1.clone(),
                None => {
                    let s = yunxin_media::Source::open(&tools, &self.abs(path)).map_err(crate::session::media_err)?;
                    opened.push((path.to_string(), s.clone()));
                    s
                }
            };
            let (w, h) = src.info().video.as_ref().map_or((LOOK, LOOK * 9 / 16), |v| v.fit_within(LOOK, LOOK));
            let m = match &c.source {
                Source::Freeze { at, .. } => *at,
                _ => c.moment_at(*t),
            };
            let f = src.frame_at(core::to_secs(m), &yunxin_media::FrameOpts::rgba(w, h)).map_err(crate::session::media_err)?;
            let (w, h) = (w as usize, h as usize);
            let g = luma(&f.data);
            let face = det.as_mut().map(|d| face_score(d, &f.data, w, h));
            all.push((Candidate { at: *t, score: 0.0, sharp: 0.0, light: lightness(&g), face, why: String::new(), dots: dots(&g, w, h) }, sharpness(&g, w, h)));
        }
        let top = all.iter().map(|a| a.1).fold(0.0, f64::max);
        for (c, raw) in all.iter_mut().filter(|a| a.1 >= 0.0) {
            c.sharp = if top > 0.0 { *raw / top } else { 0.0 };
            c.score = 0.55 * c.sharp + 0.25 * c.light + 0.2 * c.face.unwrap_or(0.0);
            let mut why = vec![format!("清楚 {:.0}%", c.sharp * 100.0), format!("亮度 {:.0}%", c.light * 100.0)];
            match c.face {
                Some(f) if f > 0.0 => why.push(format!("有脸 {:.0}%", f * 100.0)),
                Some(_) => why.push("没找到脸".into()),
                None => {}
            }
            c.why = why.join("、");
        }
        let mut ranked: Vec<Candidate> = all.into_iter().map(|a| a.0).collect();
        ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.at.cmp(&b.at)));
        let mut out: Vec<Candidate> = Vec::new();
        for c in ranked {
            if out.len() == n {
                break;
            }
            if !out.iter().any(|o| o.at == c.at || alike(&o.dots, &c.dots)) {
                out.push(c);
            }
        }
        Ok(out)
    }
}


pub fn draft_words(p: &Project) -> Vec<String> {
    let mut v: Vec<(Us, String)> = yunxin_export::project_cues(p).into_iter().map(|c| (c.start, c.text)).collect();
    for t in p.tracks.iter().filter(|t| t.kind == TrackKind::Text && !t.hidden) {
        for c in t.clips.iter().filter(|c| !c.disabled) {
            if let Source::Text(x) = &c.source {
                v.push((c.start, x.text.clone()));
            }
        }
    }
    v.sort_by_key(|x| x.0);
    let mut out: Vec<String> = Vec::new();
    for (_, s) in v {
        let s = s.trim().to_string();
        if !s.is_empty() && out.last() != Some(&s) {
            out.push(s);
        }
    }
    out
}

pub fn cover_auto(s: &mut Session, input: &Value, brain: Option<&dyn Brain>, r: &Reporter) -> Result<Reply> {
    let said = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
    let style = said("style").map(String::from);
    if let Some(st) = &style {
        if !has_style(st) {
            return Err(oops(format!("不认得封面样式 {st}")));
        }
    }
    let platform = match said("platform") {
        Some(id) => Some(*PLATFORMS.iter().find(|x| x.0 == id).ok_or_else(|| oops(format!("不认得的平台：{id}")))?),
        None => None,
    };
    let size = platform.map(|x| (x.2, x.3));
    let picks = s.cover_frames(4, r)?;
    let Some(best) = picks.first() else {
        return Err(oops("主轨上没有能当封面的画面（空的，或者全在转场里）"));
    };
    let at = best.at;
    let p = s.project();
    let a = CoverAsk {
        name: p.name.clone(),
        seconds: core::to_secs(core::duration(p)),
        size: size.unwrap_or((p.stage.width, p.stage.height)),
        place: platform.map_or(String::new(), |x| x.1.to_string()),
        words: draft_words(p),
        styles: styles().iter().map(|(id, name, about)| (id.to_string(), format!("{name}，{about}"))).collect(),
        style: style.clone(),
        ask: said("ask").unwrap_or("").to_string(),
    };
    r.report("做封面", 0, 1, "写标题");
    let (mut designs, ai, note): (Vec<Design>, bool, Option<String>) = match brain.map(|b| b.cover(&a)) {
        Some(Ok(d)) if !d.is_empty() => (d, true, None),
        Some(Err(e)) => (vec![plain(&a)], false, Some(format!("AI 没写成（{e}），标题先用片子里的话"))),
        _ => (vec![plain(&a)], false, None),
    };
    for d in &mut designs {
        if let Some(st) = &style {
            d.style = st.clone();
        } else if d.style.is_empty() {
            d.style = DEFAULT.into();
        }
    }
    let d = designs[0].clone();
    let faces = picks.iter().any(|c| c.face.is_some());
    if input.get("save") == Some(&Value::Bool(false)) {
        let mut lines = vec![format!("挑好了：第 {:.1} 秒那一帧，标题「{}」（还没存）", core::to_secs(at), d.title.replace('\n', " "))];
        lines.extend(note);
        return Ok(Reply::new(lines, json!({ "at": at, "title": d.title, "sub": d.sub, "style": d.style, "ai": ai, "faces": faces, "candidates": picks, "designs": designs })));
    }
    let text = CoverText { title: d.title.clone(), sub: d.sub.clone(), style: d.style.clone() };
    let suffix = platform.map_or(String::new(), |x| format!("-{}", x.1));
    let mut pending = PendingFiles::default();
    let (out, _) = pending.jpg(&s.dir, "导出", &format!("{}-封面{suffix}", file_head(p)))?;
    r.report("做封面", 0, 1, "出图");
    let warnings = export(s.project(), &s.dir, at, &text, &out, &s.config.font_dirs, size)?;
    let mut value = json!({ "at": at, "text": d.title, "style": d.style });
    if !d.sub.is_empty() {
        value["sub"] = json!(d.sub);
    }
    s.apply(&[Op::SetProject { path: "/cover".into(), value }], if ai { "AI 做封面" } else { "做封面" })?;
    pending.0.clear();
    let mut lines = vec![format!(
        "封面做好了：第 {:.1} 秒那一帧，标题「{}」{}，样式 {}",
        core::to_secs(at),
        d.title.replace('\n', " "),
        if d.sub.is_empty() { String::new() } else { format!("、副标题「{}」", d.sub) },
        styles().iter().find(|x| x.0 == d.style).map_or(d.style.as_str(), |x| x.1)
    )];
    lines.extend(note);
    lines.push(format!("图在 {}", out.display()));
    lines.extend(warnings.iter().cloned());
    Ok(Reply::new(
        lines,
        json!({ "at": at, "title": d.title, "sub": d.sub, "style": d.style, "image": out, "ai": ai, "faces": faces,
                "candidates": picks, "designs": designs, "warnings": warnings }),
    ))
}


pub const SHAPES: [(&str, u32, u32); 4] = [("3:4", 1080, 1440), ("16:9", 1920, 1080), ("9:16", 1080, 1920), ("1:1", 1080, 1080)];

pub fn ratio_of(d: &CoverDesign) -> String {
    SHAPES
        .iter()
        .find(|s| s.1 as u64 * d.height as u64 == s.2 as u64 * d.width as u64)
        .map_or_else(|| format!("{}×{}", d.width, d.height), |s| s.0.to_string())
}

pub fn design_for(p: &Project, size: Option<(u32, u32)>) -> Option<&CoverDesign> {
    let c = p.cover.as_ref()?;
    size.and_then(|(w, h)| c.designs.iter().find(|d| d.width as u64 * h as u64 == d.height as u64 * w as u64))
        .or_else(|| c.designs.get(c.main.unwrap_or(0)))
        .or_else(|| c.designs.first())
}

pub fn designs_of(p: &Project, fonts: &mut FontLib) -> Result<(Vec<CoverDesign>, usize)> {
    let Some(c) = &p.cover else { return Ok((Vec::new(), 0)) };
    if !c.designs.is_empty() {
        return Ok((c.designs.clone(), c.main.unwrap_or(0).min(c.designs.len() - 1)));
    }
    let (w, h) = (p.stage.width.max(2), p.stage.height.max(2));
    let q = with_text(&Project::new(w, h, p.stage.fps), 0, &CoverText::of(p), (w as f64, h as f64), fonts)?;
    let layers = q
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .map(|k| CoverLayer { source: Some(k.source.clone()), subject: None, x: 0.5 + k.visual.transform.x / w as f64, y: 0.5 + k.visual.transform.y / h as f64, scale: 1.0 })
        .collect();
    let d = CoverDesign { width: w, height: h, background: CoverBackground::Frame { at: c.at.unwrap_or(0) }, crop: None, adjust: Default::default(), layers };
    Ok((vec![d], 0))
}

fn inside(path: &str) -> bool {
    let p = Path::new(path);
    !path.is_empty() && !p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

fn safe_sticker(name: &str) -> bool {
    if yunxin_templates::shelf::sticker(name).is_some() {
        return true;
    }
    inside(name)
        && !name.contains(['\\', '\0', '\n', '\r'])
        && !name.split('/').any(|s| s.is_empty() || s.starts_with('.'))
}

fn json_paths(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                match x {
                    Value::String(s) if k == "path" => out.push(s.clone()),
                    _ => json_paths(x, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| json_paths(x, out)),
        _ => {}
    }
}

fn collect_track_paths(tracks: &[core::Track], out: &mut Vec<String>) {
    for c in tracks.iter().flat_map(|t| &t.clips) {
        match &c.source {
            Source::Video { path, .. } | Source::Image { path } | Source::Freeze { path, .. } => out.push(path.clone()),
            Source::Sticker { name } if yunxin_templates::shelf::sticker(name).is_none() => out.push(name.clone()),
            Source::Compound { tracks } => collect_track_paths(tracks, out),
            Source::Template { params, .. } => json_paths(params, out),
            _ => {}
        }
        if let Some(lut) = &c.visual.lut {
            out.push(lut.clone());
        }
        for m in &c.matte {
            out.push(m.file.clone());
        }
        if let Some(fp) = &c.face_points {
            out.push(fp.clone());
        }
    }
}

fn hash_project_media(p: &Project, dir: &Path, hash: &mut impl Hasher) {
    let mut paths = Vec::new();
    if let core::Background::Image { path } = &p.stage.background {
        paths.push(path.clone());
    }
    for f in &p.fonts {
        paths.push(f.file.clone());
    }
    collect_track_paths(&p.tracks, &mut paths);
    paths.sort();
    paths.dedup();
    for path in paths {
        path.hash(hash);
        let full = if Path::new(&path).is_absolute() { PathBuf::from(&path) } else { dir.join(&path) };
        if let Ok(m) = std::fs::metadata(&full) {
            true.hash(hash);
            m.len().hash(hash);
            let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0u128, |d| d.as_nanos());
            mtime.hash(hash);
        } else {
            false.hash(hash);
        }
    }
}

fn cover_stage_rect(d: &CoverDesign, (iw, ih): (u32, u32), out: (u32, u32), fit_cover: bool) -> [f64; 4] {
    let (w, h) = (d.width as f64, d.height as f64);
    let (iw, ih) = (iw.max(1) as f64, ih.max(1) as f64);
    let [bx, by, bw, bh] = d.crop.unwrap_or_else(|| fill_box((w, h), (iw, ih)));
    let actual_bh = bw * (ih / iw);
    let (rx, ry, rw, rh) = (bx, by + (bh - actual_bh) / 2.0, bw, actual_bh);
    let (ow, oh) = (out.0 as f64, out.1 as f64);
    if fit_cover {
        let k = (ow / w).max(oh / h);
        [(ow - w * k) / 2.0 + rx * k, (oh - h * k) / 2.0 + ry * k, rw * k, rh * k]
    } else {
        let (kx, ky) = (ow / w, oh / h);
        [rx * kx, ry * ky, rw * kx, rh * ky]
    }
}

pub fn check(d: &CoverDesign) -> Result<()> {
    if !(64..=4096).contains(&d.width) || !(64..=4096).contains(&d.height) {
        return Err(oops(format!("封面大小要在 64–4096 之间（现在 {}×{}）", d.width, d.height)));
    }
    if matches!(d.background, CoverBackground::Gradient { preset: 6.. }) {
        return Err(oops("封面渐变编号要在 0–5 之间"));
    }
    if let CoverBackground::Image { path } = &d.background {
        if !inside(path) {
            return Err(oops(format!("封面的底图要放在草稿里（相对草稿的路径）：{path}")));
        }
    }
    if let Some(c) = d.crop {
        if !c.iter().all(|v| v.is_finite()) || c[2] <= 0.0 || c[3] <= 0.0 {
            return Err(oops("封面底图摆的位置不对：[左, 上, 宽, 高]，宽高要大于 0"));
        }
    }
    for (i, l) in d.layers.iter().enumerate() {
        let n = i + 1;
        match (&l.source, &l.subject) {
            (Some(Source::Text(_)), None) => {}
            (Some(Source::Sticker { name }), None) if safe_sticker(name) => {}
            (Some(Source::Sticker { name }), None) => {
                return Err(oops(format!("封面第 {n} 层的贴纸要是素材库编号或草稿里的相对路径：{name}")));
            }
            (None, Some(m)) if inside(m) => {}
            (None, Some(m)) => return Err(oops(format!("封面第 {n} 层的遮罩图要在草稿里（相对路径）：{m}"))),
            _ => return Err(oops(format!("封面第 {n} 层要么是文字或贴纸（source），要么是抠出来的主体（subject），只给一样"))),
        }
        if ![l.x, l.y, l.scale].iter().all(|v| v.is_finite()) || !(0.01..=20.0).contains(&l.scale) {
            return Err(oops(format!("封面第 {n} 层的位置、缩放不对（x、y 是 0–1 附近的数，scale 0.01–20）")));
        }
    }
    Ok(())
}

pub fn fill_box((w, h): (f64, f64), (iw, ih): (f64, f64)) -> [f64; 4] {
    let k = (w / iw.max(1.0)).max(h / ih.max(1.0));
    let (bw, bh) = (iw * k, ih * k);
    [(w - bw) / 2.0, (h - bh) / 2.0, bw, bh]
}

fn layer_id(i: usize) -> String {
    format!("cover-layer-{i}")
}

pub fn compose(d: &CoverDesign, picture: Option<(&str, (u32, u32))>) -> Project {
    let (w, h) = (d.width as f64, d.height as f64);
    let mut q = Project::new(d.width, d.height, core::Fps::new(30, 1));
    if let CoverBackground::Color { color } = &d.background {
        q.stage.background = core::Background::Color { color: *color };
    }
    let still = |id: String, source: Source| Clip { id: core::Id(id), source, start: 0, src_in: 0, src_out: core::SECOND, ..Default::default() };
    let bg = picture.map(|(path, (iw, ih))| {
        let (iw, ih) = (iw.max(1) as f64, ih.max(1) as f64);
        let [bx, by, bw, bh] = d.crop.unwrap_or_else(|| fill_box((w, h), (iw, ih)));
        let mut c = still("cover-bg".into(), Source::Image { path: path.into() });
        let t = &mut c.visual.transform;
        let s = bw / (iw * (w / iw).min(h / ih));
        (t.x, t.y, t.scale_x, t.scale_y) = (bx + bw / 2.0 - w / 2.0, by + bh / 2.0 - h / 2.0, s, s);
        c.visual.adjust = d.adjust.clone();
        c
    });
    if let Some(c) = &bg {
        q.tracks[0].clips.push(c.clone());
    }
    for (i, l) in d.layers.iter().enumerate() {
        let (kind, clip) = match (&l.source, &l.subject, &bg) {
            (None, Some(m), Some(b)) => {
                let mut c = b.clone();
                c.id = core::Id(layer_id(i));
                c.matte = vec![core::MattePart { from: crate::cutout::STILL.0, to: crate::cutout::STILL.1, file: m.clone() }];
                c.visual.effects.push(core::EffectRef { name: "cutout".into(), params: [("softness".to_string(), f64::from(yunxin_render::CUTOUT_SOFTNESS))].into() });
                (TrackKind::Video, c)
            }
            (Some(src), None, _) => {
                let mut c = still(layer_id(i), src.clone());
                let t = &mut c.visual.transform;
                (t.x, t.y, t.scale_x, t.scale_y) = ((l.x - 0.5) * w, (l.y - 0.5) * h, l.scale, l.scale);
                (if matches!(src, Source::Sticker { .. }) { TrackKind::Sticker } else { TrackKind::Text }, c)
            }
            _ => continue,
        };
        let mut t = core::Track::new(core::Id(format!("{}-track", layer_id(i))), kind);
        t.clips.push(clip);
        q.tracks.push(t);
    }
    q
}

fn tools() -> Result<yunxin_media::Tools> {
    yunxin_media::Tools::locate(None).map_err(|_| oops("找不到 ffmpeg，软件装得不完整"))
}

pub(crate) fn project_dir(root: &Path, relative: &str) -> Result<PathBuf> {
    let mut dir = root.to_owned();
    for name in std::iter::once("").chain(relative.split('/')) {
        if !name.is_empty() {
            dir.push(name);
            match std::fs::create_dir(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io_err(format!("建不了 {relative} 目录"), e)),
            }
        }
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(oops(format!("草稿目录不是普通文件夹：{}", dir.display())));
        }
    }
    Ok(dir)
}

fn cached(file: &Path) -> Result<bool> {
    match file.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(oops("封面缓存不是普通文件")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_err("检查不了封面缓存", e)),
    }
}

#[derive(Default)]
struct PendingFiles(Vec<PathBuf>);
impl PendingFiles {
    fn jpg(&mut self, root: &Path, folder: &str, stem: &str) -> Result<(PathBuf, std::fs::File)> {
        let dir = project_dir(root, folder)?;
        for i in 1..=1000 {
            let path = dir.join(if i == 1 { format!("{stem}.jpg") } else { format!("{stem} ({i}).jpg") });
            match std::fs::File::create_new(&path) {
                Ok(file) => {
                    self.0.push(path.clone());
                    return Ok((path, file));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && path.symlink_metadata().is_ok_and(|m| m.is_file()) => continue,
                Err(e) => return Err(io_err("建不了封面文件", e)),
            }
        }
        Err(oops("封面文件重名过多，请换个名字"))
    }
}
impl Drop for PendingFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            if path.parent().is_some_and(|dir| dir.symlink_metadata().is_ok_and(|m| m.is_dir())) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

fn gradient(dir: &Path, preset: u8, w: u32, h: u32) -> Result<(String, (u32, u32))> {
    let (angle, start, middle, end, stop): (f64, u32, u32, u32, f64) = match preset {
        0 => (135., 0x111111, 0x3a3a3a, 0x3a3a3a, 1.),
        1 => (135., 0xff5a1f, 0xffd60a, 0xffd60a, 1.),
        2 => (135., 0x2b59ff, 0x00c1cd, 0x00c1cd, 1.),
        3 => (160., 0x1b1035, 0x7a3cff, 0xff4d8d, 0.55),
        4 => (180., 0x0b1d3a, 0x1f6f8b, 0x1f6f8b, 1.),
        5 => (0., 0xffe8c2, 0xf29a6b, 0x7a2e3a, 0.6),
        _ => return Err(oops("封面渐变编号要在 0–5 之间")),
    };
    let rel = format!(".yunxin/cover/gradient-{preset}-{w}x{h}.png");
    project_dir(dir, ".yunxin/cover")?;
    let path = dir.join(&rel);
    if !cached(&path)? {
        let k = (512. / w.max(h) as f64).min(1.);
        let (width, height) = ((w as f64 * k).round().max(1.) as u32, (h as f64 * k).round().max(1.) as u32);
        let (dx, dy) = (angle.to_radians().sin(), -angle.to_radians().cos());
        let (fw, fh) = (width as f64, height as f64);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
                let t = if preset == 5 {
                    (x - 0.3 * fw).hypot(y - 0.3 * fh) / (0.7 * fw.hypot(fh))
                } else {
                    (x * dx + y * dy) / (fw * dx + fh * dy)
                };
                let (a, b, f) = if t <= stop { (start, middle, t / stop) } else { (middle, end, (t - stop) / (1. - stop)) };
                for shift in [16, 8, 0] {
                    let channel = |rgb: u32| ((rgb >> shift) & 255u32) as f64;
                    rgba.push((channel(a) * (1. - f) + channel(b) * f).round() as u8);
                }
                rgba.push(255);
            }
        }
        write_picture(&tools()?, &path, (width, height), &rgba)?;
    }
    Ok((rel, (w, h)))
}

pub fn picture_of(p: &Project, dir: &Path, d: &CoverDesign, font_dirs: &[PathBuf]) -> Result<Option<(String, (u32, u32))>> {
    picture(p, dir, d, font_dirs, &mut Vec::new())
}

fn picture(p: &Project, dir: &Path, d: &CoverDesign, font_dirs: &[PathBuf], warnings: &mut Vec<String>) -> Result<Option<(String, (u32, u32))>> {
    check(d)?;
    for path in d.layers.iter().filter_map(|l| l.subject.as_deref()).chain(match &d.background {
        CoverBackground::Image { path } => Some(path.as_str()),
        _ => None,
    }) {
        let resolved = crate::session::relative(dir, &dir.join(path))?;
        if !inside(&resolved) {
            return Err(oops("封面图片或遮罩不在草稿里"));
        }
    }
    refuse_masked_originals(p, dir, d)?;
    for name in d.layers.iter().filter_map(|l| match &l.source {
        Some(Source::Sticker { name }) if yunxin_templates::shelf::sticker(name).is_none() => Some(name.as_str()),
        _ => None,
    }) {
        let resolved = crate::session::relative(dir, &dir.join(name))?;
        if !inside(&resolved) || resolved.split('/').any(|s| s.is_empty() || s.starts_with('.')) {
            return Err(oops("封面贴纸不在草稿里"));
        }
        let info = yunxin_media::probe(&tools()?, &dir.join(name)).map_err(|e| oops(format!("封面的贴纸读不了（{name}）：{e}")))?;
        if info.kind != yunxin_media::MediaKind::Image {
            return Err(oops(format!("封面的贴纸要是图片（{name} 不是）")));
        }
    }
    match &d.background {
        CoverBackground::Color { .. } => Ok(None),
        CoverBackground::Gradient { preset } => gradient(dir, *preset, d.width, d.height).map(Some),
        CoverBackground::Image { path } => {
            let info = yunxin_media::probe(&tools()?, &dir.join(path)).map_err(|e| oops(format!("封面的底图读不了（{path}）：{e}")))?;
            if info.kind != yunxin_media::MediaKind::Image {
                return Err(oops(format!("封面的底图要是图片（{path} 不是）：要用片子里的画面，底换成「片子里的一刻」")));
            }
            let size = info.video.as_ref().map(|v| v.display_size()).ok_or_else(|| oops(format!("{path} 不是图片")))?;
            Ok(Some((path.clone(), size)))
        }
        CoverBackground::Frame { at } => {
            let total = core::duration(p);
            if total <= 0 {
                return Err(oops("片子是空的，没有画面能当封面：底换成本地图片或纯色"));
            }
            let at = (*at).clamp(0, total - 1);
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (serde_json::to_string(&(&p.stage, &p.tracks)).unwrap_or_default(), at, "faces-checked-v4").hash(&mut hash);
            hash_project_media(p, dir, &mut hash);
            let rel = format!(".yunxin/cover/frame-{:016x}.png", hash.finish());
            let folder = project_dir(dir, ".yunxin/cover")?;
            let abs = dir.join(&rel);
            let notes = abs.with_extension("json");
            let (image_ready, notes_ready) = (cached(&abs)?, cached(&notes)?);
            if image_ready && notes_ready {
                *warnings = serde_json::from_slice(&std::fs::read(&notes).map_err(|e| io_err("读不了封面提醒", e))?).unwrap_or_default();
            } else {
                prune(&folder, "frame-", 7);
                let part = abs.with_extension(format!("{}.part.png", next_part()));
                std::fs::File::create_new(&part).map_err(|e| io_err("建不了临时封面", e))?;
                *warnings = yunxin_export::export_cover_full(p, dir, at, "", &part, font_dirs, None).map_err(|e| oops(format!("片子那一刻画不出来：{e}")))?;
                let cfg = crate::out::face_config();
                let checked = crate::out::StillGate::new(p, dir, font_dirs, crate::out::FaceCheck::Auto(&cfg)).check_file(at, &part, (p.stage.width, p.stage.height), &Reporter::silent());
                if let Err(e) = checked {
                    let _ = std::fs::remove_file(&part);
                    return Err(e);
                }
                let part_notes = part.with_extension("json");
                std::fs::File::create_new(&part_notes).and_then(|mut f| f.write_all(json!(warnings).to_string().as_bytes())).map_err(|e| io_err("存不了封面提醒", e))?;
                std::fs::rename(part_notes, notes).map_err(|e| io_err("存不了封面提醒", e))?;
                std::fs::rename(&part, &abs).map_err(|e| io_err("存不了封面的底图", e))?;
            }
            Ok(Some((rel, (p.stage.width, p.stage.height))))
        }
    }
}

fn refuse_masked_originals(p: &Project, dir: &Path, d: &CoverDesign) -> Result<()> {
    let real = |path: &str| {
        let full = dir.join(path);
        full.canonicalize().unwrap_or(full)
    };
    let masked: std::collections::HashSet<PathBuf> = p.all_clips().into_iter().filter(|c| c.face_mask.is_some()).filter_map(|c| c.source.path()).map(&real).collect();
    let background = match &d.background {
        CoverBackground::Image { path } => Some(path.as_str()),
        _ => None,
    };
    let layers = d.layers.iter().flat_map(|l| {
        let sticker = match &l.source {
            Some(Source::Sticker { name }) if yunxin_templates::shelf::sticker(name).is_none() => Some(name.as_str()),
            _ => None,
        };
        sticker.into_iter().chain(l.subject.as_deref())
    });
    if background.into_iter().chain(layers).any(|path| masked.contains(&real(path))) {
        return Err(oops("这张图在时间线上打过码，不能直接拿原图做封面。请改用时间线上的画面做封面，或者换一张图"));
    }
    Ok(())
}

fn prune(folder: &Path, prefix: &str, keep: usize) {
    if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) { return; }
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            e.file_type().is_ok_and(|t| t.is_file())
                && name.strip_prefix(prefix).and_then(|n| n.strip_suffix(".png")).is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, f) in v.into_iter().skip(keep) {
        let _ = std::fs::remove_file(f.with_extension("json"));
        let _ = std::fs::remove_file(f);
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Drawn {
    pub boxes: Vec<Option<[[f32; 2]; 4]>>,
    pub picture: Option<(String, (u32, u32))>,
    pub warnings: Vec<String>,
}

pub fn export_design(p: &Project, dir: &Path, d: &CoverDesign, out: &Path, size: Option<(u32, u32)>, font_dirs: &[PathBuf]) -> Result<Vec<String>> {
    let Some((width, height)) = size.filter(|&s| s != (d.width, d.height)) else {
        return Ok(draw(p, dir, d, out, None, font_dirs)?.warnings);
    };
    let mut warnings = Vec::new();
    let pic = picture(p, dir, d, font_dirs, &mut warnings)?;
    let q = compose(d, pic.as_ref().map(|(f, s)| (f.as_str(), *s)));
    if core::duration(&q) == 0 {
        return Ok(draw(p, dir, &CoverDesign { width, height, ..d.clone() }, out, None, font_dirs)?.warnings);
    }
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_err(format!("建不了 {}", parent.display()), e))?;
    }
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
    let part = out.with_extension(format!("{}.part.{ext}", next_part()));
    std::fs::File::create_new(&part).map_err(|e| io_err("建不了临时封面", e))?;
    struct PartGuard(PathBuf);
    impl Drop for PartGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let guard = PartGuard(part.clone());
    warnings.extend(yunxin_export::export_cover_full(&q, dir, 0, "", &part, font_dirs, size).map_err(|e| io_err("封面没导出来", e))?);
    if let (CoverBackground::Frame { at }, Some((_, pic_size))) = (&d.background, &pic) {
        let at = (*at).clamp(0, core::duration(p).saturating_sub(1));
        let rect = cover_stage_rect(d, *pic_size, (width, height), true);
        let cfg = crate::out::face_config();
        crate::out::StillGate::new(p, dir, font_dirs, crate::out::FaceCheck::Auto(&cfg))
            .check_file_rect(at, &part, rect, &Reporter::silent())?;
    }
    std::fs::rename(&part, out).map_err(|e| io_err("存不了封面", e))?;
    std::mem::forget(guard);
    Ok(warnings)
}

pub fn draw(p: &Project, dir: &Path, d: &CoverDesign, out: &Path, long: Option<u32>, font_dirs: &[PathBuf]) -> Result<Drawn> {
    let mut warnings = Vec::new();
    let picture = picture(p, dir, d, font_dirs, &mut warnings)?;
    let q = compose(d, picture.as_ref().map(|(f, s)| (f.as_str(), *s)));
    let k = long.map_or(1.0, |l| (l as f64 / d.width.max(d.height) as f64).min(1.0));
    let even = |v: f64| ((v.round() as u32) & !1).max(2);
    let size = if long.is_some() { (even(d.width as f64 * k), even(d.height as f64 * k)) } else { (d.width, d.height) };
    let tools = tools()?;
    let gpu = yunxin_render::Gpu::new().map_err(|e| oops(format!("显卡用不了：{e}")))?;
    let mut pr = yunxin_render::ProjectRenderer::new(&gpu, fonts_of(font_dirs));
    let mut src = yunxin_templates::gpu::TemplateSources::new(yunxin_export::MediaSources::new(&tools, dir, size), &gpu, fonts_of(font_dirs), dir, size);
    pr.render_at(&q, 0, size, &mut src).map_err(|e| oops(format!("封面画不出来：{}", e.0)))?;
    if let Some(e) = src.error.take().or_else(|| src.inner.error.take()) {
        return Err(oops(format!("封面有一层画不出来：{e}")));
    }
    let rgba = pr.compositor().read_rgba().map_err(|e| oops(format!("封面画不出来：{}", e.0)))?;
    warnings.extend_from_slice(pr.warnings());
    let quads = pr.quads_at(&q, 0, &mut src);
    if let (CoverBackground::Frame { at }, Some((_, pic_size))) = (&d.background, &picture) {
        let at = (*at).clamp(0, core::duration(p).saturating_sub(1));
        let rect = cover_stage_rect(d, *pic_size, size, false);
        let cfg = crate::out::face_config();
        crate::out::StillGate::new(p, dir, font_dirs, crate::out::FaceCheck::Auto(&cfg))
            .check_rect(at, &rgba, size, rect, &Reporter::silent())?;
    }
    write_picture(&tools, out, size, &rgba)?;
    let boxes = (0..d.layers.len()).map(|i| quads.iter().find(|(id, _)| id.0 == layer_id(i)).map(|x| x.1)).collect();
    Ok(Drawn { boxes, picture, warnings })
}

fn next_part() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn write_picture(tools: &yunxin_media::Tools, out: &Path, (w, h): (u32, u32), rgba: &[u8]) -> Result<()> {
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| io_err(format!("建不了 {}", d.display()), e))?;
    }
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
    let part = out.with_extension(format!("{}.part.{ext}", next_part()));
    std::fs::File::create_new(&part).map_err(|e| io_err("建不了临时封面", e))?;
    if ext == "png" {
        yunxin_render::harness::write_png(&part, w, h, rgba).map_err(|e| oops(format!("存不了封面：{}", e.0)))?;
    } else {
        let mut c = std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", "-q:v", "2", "-update", "1"])
            .arg(&part)
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| io_err("ffmpeg 跑不起来", e))?;
        let wrote = c.stdin.take().map(|mut i| i.write_all(rgba));
        let ok = c.wait().map(|s| s.success()).unwrap_or(false);
        if !ok || !matches!(wrote, Some(Ok(()))) {
            let _ = std::fs::remove_file(&part);
            return Err(oops(format!("封面存不成 {}", out.display())));
        }
    }
    std::fs::rename(&part, out).map_err(|e| io_err("存不了封面", e))
}

pub fn file_head(p: &Project) -> String {
    let name = crate::slides::safe(p.name.trim(), "草稿");
    let head = match p.active_timeline() {
        Some(i) => {
            let title = crate::slides::safe(&p.timelines[i].name, "时间线");
            let same = p.timelines.iter().filter(|t| crate::slides::safe(&t.name, "时间线").to_lowercase() == title.to_lowercase()).count();
            if same > 1 {
                format!("{name}-{title}-{}", crate::slides::safe(&p.timelines[i].id.0, "时间线"))
            } else {
                format!("{name}-{title}")
            }
        }
        None => name,
    };
    const LIMIT: usize = 255 - ".-封面-小红书 (1000).jpg.4294967295-18446744073709551615.part.jpg".len();
    if head.len() <= LIMIT {
        return head;
    }
    use sha2::{Digest, Sha256};
    let suffix: String = Sha256::digest(head.as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
    let end = head.floor_char_boundary(LIMIT - suffix.len() - 1);
    format!("{}-{suffix}", &head[..end])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveAsk {
    designs: Vec<CoverDesign>,
    #[serde(default)]
    main: Option<usize>,
}

fn parse_save_ask(value: &Value) -> Result<(Vec<CoverDesign>, usize)> {
    let ask: SaveAsk = serde_json::from_value(value.clone()).map_err(|e| oops(format!("cover 写得不对：{e}")))?;
    if ask.designs.is_empty() || ask.designs.len() > 8 {
        return Err(oops("封面要 1–8 张"));
    }
    let main = ask.main.unwrap_or(0);
    if main >= ask.designs.len() {
        return Err(oops(format!("主封面是第 {main} 张，可只有 {} 张", ask.designs.len())));
    }
    for (i, d) in ask.designs.iter().enumerate() {
        check(d)?;
        if ask.designs[..i].iter().any(|old| old.width as u64 * d.height as u64 == d.width as u64 * old.height as u64) {
            return Err(oops("每种比例只能有一张封面"));
        }
    }
    Ok((ask.designs, main))
}

fn parse_subject_background(value: &Value) -> Result<CoverBackground> {
    let background: CoverBackground = serde_json::from_value(value.clone()).map_err(|e| oops(format!("background 写得不对：{e}")))?;
    match &background {
        CoverBackground::Frame { .. } => Ok(background),
        CoverBackground::Image { path } => {
            if !inside(path) {
                return Err(oops(format!("封面的底图要放在草稿里（相对草稿的路径）：{path}")));
            }
            Ok(background)
        }
        _ => Err(oops("请先把底换成片子里的一刻或一张图")),
    }
}

pub fn cover_save(s: &mut Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let (designs, main) = parse_save_ask(input.get("cover").unwrap_or(&Value::Null))?;
    let p = s.project().clone();
    let key = p.active_timeline().map_or_else(|| "main".to_string(), |i| crate::slides::safe(&p.timelines[i].id.0, "时间线"));
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let head = file_head(&p);
    let (mut files, mut exports, mut warnings) = (Vec::new(), Vec::new(), Vec::new());
    let mut pending = PendingFiles::default();
    for (i, d) in designs.iter().enumerate() {
        r.check()?;
        let ratio = ratio_of(d).replace(':', "x");
        r.report("做封面", i as u64, designs.len() as u64, &ratio);
        let (path, _) = pending.jpg(&s.dir, "封面", &format!("{key}-{ratio}-{stamp}"))?;
        let got = draw(&p, &s.dir, d, &path, None, &s.config.font_dirs)?;
        warnings.extend(got.warnings.into_iter().filter(|w| !warnings.contains(w)).collect::<Vec<_>>());
        files.push(crate::session::relative(&s.dir, &path)?);
    }
    for (file, d) in files.iter().zip(&designs) {
        r.check()?;
        let ratio = ratio_of(d).replace(':', "x");
        let (out, mut dest) = pending.jpg(&s.dir, "导出", &format!("{head}-封面-{ratio}"))?;
        std::fs::File::open(s.abs(file)).and_then(|mut src| std::io::copy(&mut src, &mut dest)).map_err(|e| io_err("封面拷不到 导出 文件夹", e))?;
        exports.push(out);
    }
    r.check()?;
    let mut cover = core::Cover::default();
    if let CoverBackground::Frame { at } = designs[main].background {
        cover.at = Some(at);
    }
    (cover.designs, cover.main, cover.image) = (designs, Some(main), Some(files[main].clone()));
    let value = serde_json::to_value(&cover).map_err(|e| oops(e.to_string()))?;
    s.apply(&[Op::SetProject { path: "/cover".into(), value }], "做封面")?;
    pending.0.clear();
    let mut lines = vec![format!("封面存好了：{} 张（{}），主封面是 {}", files.len(), cover.designs.iter().map(ratio_of).collect::<Vec<_>>().join("、"), ratio_of(&cover.designs[main]))];
    lines.push(format!("图在 {}", exports[main].display()));
    lines.extend(warnings.iter().cloned());
    let abs: Vec<PathBuf> = files.iter().map(|f| s.abs(f)).collect();
    Ok(Reply::new(lines, json!({ "image": abs[main], "files": abs, "exports": exports, "warnings": warnings })))
}

pub fn cover_subject(s: &Session, input: &Value, r: &Reporter) -> Result<Reply> {
    let background = parse_subject_background(input.get("background").unwrap_or(&Value::Null))?;
    let (model, lib) = s.matting()?;
    let p = s.project();
    let d = CoverDesign { width: p.stage.width.clamp(64, 4096), height: p.stage.height.clamp(64, 4096), background, crop: None, adjust: Default::default(), layers: Vec::new() };
    r.report("抠出主体", 0, 2, "准备底图");
    let (pic, (w, h)) = picture_of(p, &s.dir, &d, &s.config.font_dirs)?.ok_or_else(|| oops("纯色底没有东西可抠：先把底换成片子里的一刻或一张图"))?;
    let file = s.abs(&pic);
    let key = yunxin_media::file_key(&file).map_err(|e| io_err(format!("读不了 {pic}"), e))?;
    let rel = format!("{}/{key}/still.png", crate::cutout::DIR);
    if !s.abs(&rel).is_file() {
        r.report("抠出主体", 1, 2, "抠图");
        let mut net = yunxin_vision::matte::Modnet::new(&model, &lib, yunxin_vision::matte::work_size(w, h), true)?;
        std::fs::create_dir_all(s.abs(&format!("{}/{key}", crate::cutout::DIR))).map_err(|e| io_err("建不了遮罩文件夹", e))?;
        yunxin_vision::matte::matte_still(&mut net, &file, &s.abs(&rel))?;
    }
    r.report("抠出主体", 2, 2, "");
    Ok(Reply::new(vec!["主体抠好了：放在封面最上面一层，字可以挪到它后面（层往下挪）".into()], json!({ "subject": rel })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 清楚的方差大_亮度居中的分高() {
        let (w, h) = (64, 64);
        let sharp: Vec<f32> = (0..w * h).map(|i| if (i % w / 4 + i / w / 4) % 2 == 0 { 30.0 } else { 220.0 }).collect();
        let blur: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                let mut s = 0.0;
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        let (xx, yy) = ((x + dx).clamp(0, w as i64 - 1) as usize, (y + dy).clamp(0, h as i64 - 1) as usize);
                        s += sharp[yy * w + xx];
                    }
                }
                s / 25.0
            })
            .collect();
        assert!(sharpness(&sharp, w, h) > 3.0 * sharpness(&blur, w, h));
        assert!(lightness(&vec![115.0; 100]) > 0.95);
        assert!(lightness(&vec![250.0; 100]) < 0.05 && lightness(&vec![3.0; 100]) < 0.05);
        assert!(alike(&dots(&sharp, w, h), &dots(&sharp, w, h)) && !alike(&dots(&sharp, w, h), &dots(&vec![128.0; w * h], w, h)));
    }

    #[test]
    fn 样式表_裁成别的比例时字按露出那块放() {
        assert_eq!(styles().len(), 19);
        assert!(has_style("classic") && has_style("tag-red") && !has_style("neon"));
        let p = Project::new(1080, 1920, core::Fps::new(30, 1));
        assert_eq!(view_of(&p, None), (1080.0, 1920.0));
        let (w, h) = view_of(&p, Some((1920, 1080)));
        assert!((w - 1080.0).abs() < 1e-6 && (h - 607.5).abs() < 1e-6);
        let mut fonts = fonts_of(&[]);
        let q = with_text(&p, 0, &CoverText { title: "新店开业".into(), sub: "欢迎光临".into(), style: "pop".into() }, (1080.0, 1920.0), &mut fonts).unwrap();
        assert_eq!(q.tracks.len(), p.tracks.len() + 2);
        let title = &q.tracks[q.tracks.len() - 2].clips[0];
        assert!(matches!(&title.source, Source::Text(t) if t.word_art.as_deref() == Some("pop") && t.style.weight == 900));
        assert!((title.visual.transform.y + 192.0).abs() < 1e-6, "标题中心在 0.4 高");
        assert!(with_text(&p, 0, &CoverText { title: "x".into(), style: "neon".into(), ..Default::default() }, (1080.0, 1920.0), &mut fonts).is_err());
        assert_eq!(with_text(&p, 0, &CoverText::default(), (1080.0, 1920.0), &mut fonts).unwrap().tracks.len(), p.tracks.len());
    }
}
