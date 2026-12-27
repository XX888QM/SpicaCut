use crate::{
    error::{CmdError, Res},
    lang::tr,
    App,
};
use base64::Engine;
use serde_json::{json, Value};
use std::{collections::VecDeque, path::Path, sync::Mutex};
use yunxin_core::{
    self as core, faces::FacePoints, Clip, ClipFill, CoverBackground, Crop, Keyframe, Op, Project,
    Prop, Source, TrackKind, Transform, Us, SECOND,
};
use yunxin_media::{FrameOpts, Source as Video};
use yunxin_render_text::{core_style::caption_style, layout::layout, Fit, FontLib};

struct Target {
    size: (u32, u32),
    safe: [u32; 4],
    name: &'static str,
}

fn target(platform: &str) -> Res<Target> {
    let (size, safe, name) = match platform {
        "douyin" => ((1080, 1920), [10, 18, 24, 7], tr("抖音竖屏", "Douyin")),
        "red" => ((1080, 1440), [10, 12, 18, 8], tr("小红书", "RedNote")),
        "channels" => ((1080, 1920), [9, 16, 22, 7], tr("视频号", "Channels")),
        "bili" => ((1920, 1080), [12, 6, 14, 6], tr("B站横屏", "Bilibili")),
        "moments" => ((1080, 1920), [8, 8, 15, 8], tr("朋友圈短版", "Moments")),
        _ => {
            return Err(CmdError::invalid(tr(
                "请重新选择平台",
                "Choose a platform again",
            )))
        }
    };
    Ok(Target { size, safe, name })
}

struct Runs {
    active: Vec<(String, bool)>,
    early: VecDeque<String>,
}
static RUNNING: Mutex<Runs> = Mutex::new(Runs {
    active: Vec::new(),
    early: VecDeque::new(),
});

pub fn cancel(token: &str) {
    let mut runs = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, cancelled)) = runs.active.iter_mut().find(|(t, _)| t == token) {
        *cancelled = true;
    } else if !token.is_empty() && token.len() <= 128 {
        runs.early.retain(|t| t != token);
        runs.early.push_front(token.to_owned());
        runs.early.truncate(32);
    }
}

struct Run<'a>(&'a str);

impl Drop for Run<'_> {
    fn drop(&mut self) {
        RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .retain(|(t, _)| t != self.0);
    }
}

impl<'a> Run<'a> {
    fn start(token: &'a str) -> Res<Self> {
        let mut all = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if all.early.iter().any(|t| t == token) {
            return Err(CmdError::new("cancelled", tr("已停止", "Stopped")));
        }
        if token.len() > 128 || all.active.iter().any(|(t, _)| t == token) {
            return Err(CmdError::busy(tr(
                "正在处理这个版本",
                "Already processing this version",
            )));
        }
        all.active.push((token.to_owned(), false));
        Ok(Self(token))
    }

    fn check(&self) -> Res<()> {
        if RUNNING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .iter()
            .any(|(t, cancelled)| t == self.0 && !cancelled)
        {
            Ok(())
        } else {
            Err(CmdError::new("cancelled", tr("已停止", "Stopped")))
        }
    }
}

fn shorten(p: &mut Project, limit: Us) -> Res<()> {
    let end = p
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .map(Clip::end)
        .max()
        .unwrap_or(0);
    if end <= limit {
        return Ok(());
    }
    if p.tracks
        .iter()
        .any(|t| t.locked && t.clips.iter().any(|c| c.end() > limit))
    {
        return Err(CmdError::invalid(tr(
            "短版截取范围外仍有锁定片段，请先解锁对应轨道",
            "Unlock tracks that extend beyond the short cut first",
        )));
    }
    p.markers.retain(|m| m.at < limit);
    *p = core::apply(p, &[Op::CutRange { start: limit, end }])?.project;
    let last = (core::duration(p) - 1).max(0);
    if let Some(cover) = &mut p.cover {
        if let Some(t) = &mut cover.at {
            *t = (*t).min(last);
        }
        for design in &mut cover.designs {
            if let CoverBackground::Frame { at } = &mut design.background {
                *at = (*at).min(last);
            }
        }
    }
    Ok(())
}

type Point = (f64, f64);
type PathKeys = Vec<(Us, Point)>;

fn face_keys(c: &Clip, dir: &Path) -> PathKeys {
    let points = c.face_points.as_ref().and_then(|path| {
        let file = dir.join(path).canonicalize().ok()?;
        if !file.starts_with(dir.canonicalize().ok()?.join(core::faces::FACES_DIR)) {
            return None;
        }
        FacePoints::parse(&std::fs::read_to_string(file).ok()?)
    });
    let mask = c
        .face_mask
        .as_ref()
        .filter(|m| m.faces && m.picks.is_empty());
    if points.is_none() && mask.is_none() {
        return vec![];
    }
    let step = (c.src_len() / 1200).max(SECOND / 4) as usize;
    (c.src_in..c.src_out)
        .step_by(step)
        .filter_map(|m| {
            let face = points.as_ref().and_then(|p| {
                p.at(m)
                    .into_iter()
                    .filter(|f| f.weight >= 0.4)
                    .max_by(|a, b| (a.bbox[2] * a.bbox[3]).total_cmp(&(b.bbox[2] * b.bbox[3])))
                    .map(|f| {
                        let [x, y, w, h] = f.bbox;
                        ((x + w / 2.) as f64, (y + h / 2.) as f64)
                    })
            });
            let pos = face.or_else(|| {
                mask?
                    .at(m)
                    .iter()
                    .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
                    .map(|b| (b.x + b.w / 2., b.y + b.h / 2.))
            })?;
            Some((m, pos))
        })
        .collect()
}

fn motion(prev: &[u8], pixels: &[u8], w: usize) -> Option<Point> {
    let (mut x, mut y, mut count) = (0usize, 0usize, 0usize);
    for (i, (a, b)) in prev.chunks_exact(4).zip(pixels.chunks_exact(4)).enumerate() {
        let diff = (0..3).map(|j| a[j].abs_diff(b[j]) as usize).sum::<usize>();
        if diff >= 90 {
            x += i % w;
            y += i / w;
            count += 1;
        }
    }
    let n = pixels.len() / 4;
    if count == 0 || count * 350 < n || count * 3 > n {
        return None;
    }
    let coord = |sum: usize, size: usize| (sum as f64 / count as f64 + 0.5) / size as f64;
    Some((coord(x, w), coord(y, n / w)))
}

static MOTION: Mutex<VecDeque<((String, Us, Us), PathKeys)>> = Mutex::new(VecDeque::new());

fn movement(src: &Video, file: &Path, c: &Clip, run: &Run<'_>) -> Res<PathKeys> {
    let key = (yunxin_media::file_key(file)?, c.src_in, c.src_out);
    if let Some((_, keys)) = MOTION
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(k, _)| k == &key)
    {
        return Ok(keys.clone());
    }
    let (w, h) = src.info().video.as_ref().unwrap().fit_within(112, 112);
    let opts = FrameOpts {
        fps: Some((600. / core::to_secs(c.src_len())).min(4.)),
        ..FrameOpts::rgba(w, h)
    };
    let mut prev = vec![];
    let mut prev_t = c.src_in;
    let mut keys = vec![];
    for frame in src.frames(core::to_secs(c.src_in), core::to_secs(c.src_out), &opts)? {
        run.check()?;
        let frame = frame?;
        if let Some(pos) = motion(&prev, &frame.data, w as usize) {
            keys.push((prev_t.midpoint(core::secs(frame.t)), pos));
        }
        prev_t = core::secs(frame.t);
        prev = frame.data;
    }
    let mut cache = MOTION.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= 128 {
        cache.pop_front();
    }
    cache.push_back((key, keys.clone()));
    Ok(keys)
}

fn follow(c: &mut Clip, source: (u32, u32), size: (u32, u32), anchors: PathKeys) -> bool {
    let (w, h) = (size.0 as f64, size.1 as f64);
    let t = &c.visual.transform;
    let mut xkeys = vec![];
    let mut ykeys = vec![];
    let mut prev: Option<Point> = None;
    for (at, (ax, ay)) in anchors {
        let (x, y, _, _) = yunxin_engine::picture::cover(
            source.0 as f64,
            source.1 as f64,
            w,
            h,
            [0., 0., w, h],
            (ax, ay),
            (t.flip_h, t.flip_v),
        );
        let (x, y) = prev.map_or((x, y), |(px, py)| {
            (px * 0.35 + x * 0.65, py * 0.35 + y * 0.65)
        });
        prev = Some((x, y));
        xkeys.push(Keyframe {
            at,
            value: x,
            ..Default::default()
        });
        ykeys.push(Keyframe {
            at,
            value: y,
            ..Default::default()
        });
    }
    let mut tracked = false;
    for (prop, keys) in [(Prop::X, xkeys), (Prop::Y, ykeys)] {
        if keys.iter().any(|k| k.value.abs() >= 1.) {
            c.keyframes.insert(prop, keys);
            tracked = true;
        }
    }
    tracked
}

fn custom(c: &Clip) -> bool {
    let t = &c.visual.transform;
    c.visual.crop != Crop::default()
        || c.visual.mask.is_some()
        || c.visual.fill.is_some()
        || c.visual.corner_radius != 0.
        || t.x != 0.
        || t.y != 0.
        || t.scale_x != 1.
        || t.scale_y != 1.
        || t.rotation != 0.
        || c.keyframes.keys().any(|p| {
            matches!(
                p,
                Prop::X
                    | Prop::Y
                    | Prop::Rotation
                    | Prop::ScaleX
                    | Prop::ScaleY
                    | Prop::CropLeft
                    | Prop::CropRight
                    | Prop::CropTop
                    | Prop::CropBottom
            )
        })
}

fn auto_framed(clips: &[Clip], index: usize) -> bool {
    let c = &clips[index];
    let t = &c.visual.transform;
    c.id.0.starts_with(crate::batch::AUTO_FRAME)
        && c.visual.crop == Crop::default()
        && c.visual.mask.is_none()
        && c.visual.fill.is_none()
        && (t.x, t.y, t.scale_x, t.scale_y, t.rotation) == (0., 0., 1., 1., 0.)
        && crate::batch::matches_motion(clips, index)
}

fn peak_scale(c: &Clip, t: &Transform) -> Point {
    let peak = |prop, base: f64| {
        c.keyframes
            .get(&prop)
            .into_iter()
            .flatten()
            .map(|k| k.value)
            .fold(base, f64::max)
    };
    (peak(Prop::ScaleX, t.scale_x), peak(Prop::ScaleY, t.scale_y))
}

fn max_width(target: &Target, old: Option<f64>, sx: f64) -> f64 {
    let [_, right, _, left] = target.safe;
    old.unwrap_or(1.)
        .min((0.96 - (left + right) as f64 / 100.) / sx.max(1.))
}

fn place_box(c: &mut Clip, t: &mut Transform, target: &Target, old: (u32, u32), size: Point) {
    let [top, right, bottom, left] = target.safe.map(|x| x as f64 / 100.);
    let (w, h) = (target.size.0 as f64, target.size.1 as f64);
    let (room_w, room_h) = (w * (0.96 - left - right), h * (0.96 - top - bottom));
    let (sx, sy) = peak_scale(c, t);
    let (mut tw, mut th) = (size.0 * sx, size.1 * sy);
    if t.rotation != 0. || c.keyframes.contains_key(&Prop::Rotation) {
        let diag = tw.hypot(th);
        (tw, th) = (diag, diag);
    }
    let k = (room_w / tw.max(1.)).min(room_h / th.max(1.)).min(1.);
    let (dx, dy) = (
        (room_w - tw * k).max(0.) / 2.,
        (room_h - th * k).max(0.) / 2.,
    );
    let (cx, cy) = (w * (left - right) / 2., h * (top - bottom) / 2.);
    let x = |v: f64| (v * w / old.0.max(1) as f64).clamp(cx - dx, cx + dx);
    let y = |v: f64| (v * h / old.1.max(1) as f64).clamp(cy - dy, cy + dy);
    t.x = x(t.x);
    t.y = y(t.y);
    t.scale_x *= k;
    t.scale_y *= k;
    for (prop, keys) in &mut c.keyframes {
        for key in keys {
            key.value = match prop {
                Prop::X => x(key.value),
                Prop::Y => y(key.value),
                Prop::ScaleX | Prop::ScaleY => key.value * k,
                _ => continue,
            };
        }
    }
}

fn generated(track: &core::Track) -> bool {
    let id = track.id.as_str();
    let brand = id.starts_with("yx-brand-");
    match track.kind {
        TrackKind::Text => {
            brand
                || id == "shop"
                || id
                    .strip_prefix("heading")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        }
        TrackKind::Video => !track.main && (brand || id == "logo"),
        _ => false,
    }
}

fn place_title(c: &mut Clip, target: &Target, old: (u32, u32), fonts: &mut FontLib) {
    use yunxin_render_text::core_style::{runs, text_style};
    let mut t = c.visual.transform.clone();
    let (sx, _) = peak_scale(c, &t);
    let Source::Text(content) = &mut c.source else {
        return;
    };
    let (w, h) = target.size;
    let width = max_width(target, content.max_width, sx);
    content.max_width = Some(width);
    content.style.size = content.style.size.min(w.min(h) as f64 * 0.08);
    let mut style = text_style(&content.style, content.word_art.as_deref(), 1.);
    style.runs = runs(&content.runs);
    let measured = layout(
        fonts,
        &content.text,
        &style,
        Fit {
            max: Some((width * w as f64) as f32),
            balance: false,
        },
    );
    let stroke = style.strokes.iter().map(|s| s.width).fold(0., f32::max);
    let (px, py) = style
        .background
        .as_ref()
        .map_or((0., 0.), |b| (b.pad_x, b.pad_y));
    let size = (
        (measured.width + 2. * style.size * px.max(stroke)) as f64,
        (measured.height + 2. * style.size * py.max(stroke)) as f64,
    );
    place_box(c, &mut t, target, old, size);
    c.visual.transform = t;
}

fn place_caption(
    c: &mut Clip,
    shared: &core::CaptionStyle,
    target: &Target,
    old: (u32, u32),
    fonts: &mut FontLib,
) {
    let Source::Cue(cue) = &c.source else { return };
    let mut style = c.caption_style.as_ref().unwrap_or(shared).clone();
    let mut t = if c.visual.transform == Transform::default() {
        style.transform.clone()
    } else {
        c.visual.transform.clone()
    };
    style.max_width = Some(max_width(target, style.max_width, peak_scale(c, &t).0));
    let st = caption_style(&style, target.size, 1.);
    let fit = Fit {
        max: Some(target.size.0 as f32 * st.max_width),
        balance: st.balance,
    };
    let main = layout(fonts, &cue.text, &st.text, fit);
    let (mut tw, mut th) = (main.width, main.height);
    if let Some(second) = cue.second.as_deref().filter(|s| !s.trim().is_empty()) {
        let sub = st.second.unwrap_or_else(|| yunxin_render_text::TextStyle {
            size: st.text.size * 0.6,
            ..st.text.clone()
        });
        let other = layout(fonts, second, &sub, fit);
        tw = tw.max(other.width);
        th += other.height + 0.15 * st.text.size;
    }
    place_box(c, &mut t, target, old, (tw as f64, th as f64));
    if c.visual.transform != Transform::default()
        || c.keyframes.keys().any(|p| {
            matches!(
                p,
                Prop::X | Prop::Y | Prop::ScaleX | Prop::ScaleY | Prop::Rotation
            )
        })
    {
        c.visual.transform = t;
    } else {
        style.transform = t;
    }
    if style != *shared {
        c.caption_style = Some(style);
    }
}

fn open_fonts(app: &App, fonts: &[core::DraftFont], dir: &Path) -> FontLib {
    let mut f = yunxin_engine::cover::fonts_of(&[crate::models::font_dir(app.models.store())]);
    for font in fonts {
        let _ = f.load_file(dir.join(&font.file));
    }
    f
}

fn poster(app: &App, p: &Project, dir: &Path) -> Option<String> {
    let tmp = tempfile::tempdir().ok()?;
    let jpg = tmp.path().join("preview.jpg");
    let at = p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Caption && !t.hidden)
        .flat_map(|t| &t.clips)
        .find(|c| !c.disabled && c.start < core::duration(p))
        .map_or_else(|| crate::preview::cover_time(p), |c| c.start + c.len() / 2)
        .clamp(0, core::duration(p).saturating_sub(1));
    let fonts = [crate::models::font_dir(app.models.store())];
    let size = (p.stage.width / 3, p.stage.height / 3);
    yunxin_export::export_cover_full(p, dir, at, "", &jpg, &fonts, Some(size)).ok()?;
    let (sw, sh) = (p.stage.width.max(2) as f64, p.stage.height.max(2) as f64);
    let k = (size.0 as f64 / sw).max(size.1 as f64 / sh);
    let pic = ((sw * k).round() as u32, (sh * k).round() as u32);
    let cfg = yunxin_engine::out::face_config();
    yunxin_engine::out::StillGate::new(
        p,
        dir,
        &fonts,
        yunxin_engine::out::FaceCheck::Auto(&cfg),
    )
    .check_file(at, &jpg, pic, &core::Reporter::silent())
    .ok()?;
    Some(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(std::fs::read(jpg).ok()?)
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn version(
    app: &App,
    id: &str,
    platform: &str,
    mode: &str,
    seconds: u32,
    preview: bool,
    token: &str,
    revision: Option<u64>,
) -> Res<Value> {
    let run = Run::start(token)?;
    let target = target(platform)?;
    if !matches!(mode, "follow" | "center" | "fit") || !matches!(seconds, 15 | 30 | 60) {
        return Err(CmdError::invalid(tr(
            "请重新选择构图和时长",
            "Choose framing and duration again",
        )));
    }
    let dir = app.store.dir(id)?;
    let snapshot = app.sessions.snapshot(id)?;
    let stale = || {
        CmdError::new(
            "stale",
            tr(
                "原草稿已更新，请重新预览后再试",
                "The original draft changed. Preview it again",
            ),
        )
    };
    if revision.is_some_and(|r| r != snapshot.revision) {
        return Err(stale());
    }
    let mut p = snapshot.project;
    crate::highlights::detach_current(&mut p);
    if platform == "moments" {
        shorten(&mut p, seconds as Us * SECOND)?;
    }
    let duration = core::duration(&p);
    if duration <= 0
        || !p
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Video && !t.hidden && t.clips.iter().any(|c| !c.disabled))
    {
        return Err(CmdError::invalid(tr(
            "当前时间线没有可见画面，先添加视频或图片",
            "Add a visible video or image to the current timeline first",
        )));
    }
    let old = (p.stage.width, p.stage.height);
    (p.stage.width, p.stage.height) = target.size;
    if let Some(cover) = &mut p.cover {
        let main = cover
            .designs
            .get(cover.main.unwrap_or(0))
            .or_else(|| cover.designs.first());
        match main.map(|d| &d.background) {
            Some(CoverBackground::Frame { at }) => {
                cover.at = Some((*at).clamp(0, duration - 1));
                cover.image = None;
            }
            None if cover.at.is_some() => cover.image = None,
            _ => {}
        }
    }
    let suffix = format!(" · {}", target.name);
    p.name = p
        .name
        .chars()
        .take(80 - suffix.chars().count())
        .collect::<String>()
        + &suffix;
    let (mut tracked, mut centered, mut preserved, mut captions, mut layers) = (0, 0, 0, 0, 0);
    let mut fonts = None;
    let free = Target {
        safe: [0; 4],
        ..target
    };
    for track in &mut p.tracks {
        let overlay = generated(track);
        let user = !overlay
            && !track.main
            && matches!(
                track.kind,
                TrackKind::Video | TrackKind::Text | TrackKind::Sticker
            );
        if track.hidden || !(track.main || track.kind == TrackKind::Caption || overlay || user) {
            continue;
        }
        let mut common = None;
        for i in 0..track.clips.len() {
            run.check()?;
            let automatic = track.main && auto_framed(&track.clips, i);
            let c = &mut track.clips[i];
            if c.disabled {
                continue;
            }
            if track.locked {
                preserved += 1;
                continue;
            }
            if user {
                layers += 1;
                if track.kind == TrackKind::Text {
                    let fonts = fonts.get_or_insert_with(|| open_fonts(app, &p.fonts, &dir));
                    place_title(c, &free, old, fonts);
                } else if !matches!(c.source, Source::Audio { .. } | Source::Effect { .. }) {
                    let mut t = c.visual.transform.clone();
                    let canvas = (free.size.0 as f64, free.size.1 as f64);
                    place_box(c, &mut t, &free, old, canvas);
                    c.visual.transform = t;
                }
                continue;
            }
            if overlay && track.kind == TrackKind::Video {
                if matches!(c.source, Source::Image { .. }) {
                    let mut t = c.visual.transform.clone();
                    place_box(
                        c,
                        &mut t,
                        &target,
                        old,
                        (target.size.0 as f64, target.size.1 as f64),
                    );
                    c.visual.transform = t;
                }
                continue;
            }
            if track.kind == TrackKind::Caption || overlay {
                let fonts = fonts.get_or_insert_with(|| open_fonts(app, &p.fonts, &dir));
                if overlay {
                    place_title(c, &target, old, fonts);
                    continue;
                }
                let shared = track.caption_style.get_or_insert_default();
                let inherited = c.caption_style.is_none() && !custom(c);
                place_caption(c, shared, &target, old, fonts);
                if inherited {
                    let style = c.caption_style.take().unwrap_or_else(|| shared.clone());
                    if *common.get_or_insert_with(|| style.clone()) != style {
                        c.caption_style = Some(style);
                    }
                }
                captions += 1;
                continue;
            }
            if automatic {
                for p in [Prop::X, Prop::Y, Prop::ScaleX, Prop::ScaleY] {
                    c.keyframes.remove(&p);
                }
                c.visual.corner_radius = 0.;
            }
            if custom(c) || c.source.path().is_none() {
                preserved += 1;
                continue;
            }
            c.visual.fill = Some(if mode == "fit" {
                ClipFill::Blur
            } else {
                ClipFill::Cover
            });
            if mode == "follow" && matches!(c.source, Source::Video { .. }) {
                let file = dir.join(c.source.path().unwrap());
                let src = Video::open(app.media.tools()?, &file).map_err(|_| {
                    CmdError::invalid(tr(
                        "主轨素材无法读取，请先在素材栏找回文件",
                        "Relink unreadable main-track media in the media bin first",
                    ))
                })?;
                let size = src.info().video.as_ref().unwrap().display_size();
                if size.0 as u64 * p.stage.height as u64 != size.1 as u64 * p.stage.width as u64 {
                    let mut anchors = face_keys(c, &dir);
                    if anchors.is_empty() {
                        anchors = movement(&src, &file, c, &run)?;
                    }
                    if follow(c, size, target.size, anchors) {
                        tracked += 1;
                        continue;
                    }
                }
            }
            centered += 1;
        }
        if common.is_some() {
            track.caption_style = common;
        }
    }
    run.check()?;
    let mut result = json!({"duration":duration, "safe":target.safe, "tracked":tracked, "centered":centered, "preserved":preserved,"captions":captions, "layers":layers});
    if preview {
        result["poster"] = json!(poster(app, &p, &dir));
        run.check()?;
    } else {
        if app.sessions.snapshot(id)?.revision != snapshot.revision {
            return Err(stale());
        }
        run.check()?;
        result["draft"] = json!(crate::highlights::save_copy_checked(app, id, &p, || run.check())?);
    }
    Ok(result)
}
