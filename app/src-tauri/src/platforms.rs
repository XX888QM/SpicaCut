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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use yunxin_core::{CueContent, FaceMask, MaskRegion, Speed, Track};

    #[test]
    fn generated_titles_and_logos_stay_visible_across_aspect_changes() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let app = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let image = d.join("logo.png");
        yunxin_render::harness::write_png(&image, 16, 16, &[255; 16 * 16 * 4]).unwrap();
        let mut fonts = yunxin_engine::cover::fonts_of(&[]);
        for (old_w, old_h, platform) in [(1080, 1920, "bili"), (1920, 1080, "douyin")] {
            let mut p = Project::new(old_w, old_h, Default::default());
            p.tracks[0].clips.push(Clip::new(
                "video".into(),
                Source::default(),
                0,
                0,
                4 * SECOND,
            ));
            let mut title = Track::new("shop".into(), TrackKind::Text);
            for (index, words) in ["特价", "门店地址及购车咨询\n到店预约可提供详细介绍"]
                .iter()
                .enumerate()
            {
                let mut content = core::TextContent {
                    text: words.to_string(),
                    max_width: Some(0.82),
                    ..Default::default()
                };
                content.style.size = if index == 0 { 68. } else { 130. };
                let mut clip = Clip::new(
                    format!("title{index}").into(),
                    Source::Text(Box::new(content)),
                    index as Us * 2 * SECOND,
                    0,
                    2 * SECOND,
                );
                let y = if index == 0 { -605. } else { -390. } * old_h as f64 / 1920.;
                clip.visual.transform.y = y;
                for (prop, from, to) in [(Prop::X, -95., -32.), (Prop::Y, y + 40., y)] {
                    clip.keyframes.insert(
                        prop,
                        vec![
                            Keyframe {
                                value: from,
                                ease: core::Ease::EaseInOut,
                                ..Default::default()
                            },
                            Keyframe {
                                value: to,
                                at: 390000,
                                ..Default::default()
                            },
                        ],
                    );
                }
                title.clips.push(clip);
            }
            let mut logo = Track::new("logo".into(), TrackKind::Video);
            let mut icon = Clip::new(
                "icon".into(),
                Source::Image {
                    path: image.display().to_string(),
                },
                0,
                0,
                4 * SECOND,
            );
            icon.visual.transform = Transform {
                x: old_w as f64 * 0.37,
                y: old_h as f64 * -0.38,
                scale_x: 0.13,
                scale_y: 0.13,
                ..Default::default()
            };
            logo.clips.push(icon);
            let mut manual = title.clone();
            manual.id = "heading-custom".into();
            for c in &mut manual.clips {
                c.id.0.push_str("-custom");
            }
            p.tracks.extend([title, logo, manual]);
            for (title_id, logo_id) in [
                ("shop", "logo"),
                ("yx-brand-shop", "yx-brand-logo"),
                ("heading1", "yx-brand-abcd"),
                ("yx-brand-efgh", "logo"),
            ] {
                p.tracks[1].id = title_id.into();
                p.tracks[2].id = logo_id.into();
                let id = app.store.create(Some("成片"), |_| json!(p)).unwrap().id;
                let got =
                    version(&app, &id, platform, "center", 15, false, "generated", None).unwrap();
                let out = app
                    .sessions
                    .snapshot(got["draft"]["id"].as_str().unwrap())
                    .unwrap()
                    .project;
                assert_ne!(out.tracks[3], p.tracks[3]);
                assert_eq!(
                    out.tracks[1].clips[0].keyframes[&Prop::X][0].ease,
                    core::Ease::EaseInOut
                );
                let (w, h) = (out.stage.width as f64, out.stage.height as f64);
                let [top, right, bottom, left] =
                    target(platform).unwrap().safe.map(|n| n as f64 / 100.);
                for time in [0, 195000, SECOND, 2 * SECOND, 3 * SECOND, 4 * SECOND - 1] {
                    let mut count = 0;
                    for l in core::layers_at(&out, time)
                        .into_iter()
                        .filter(|l| l.track.as_str() == title_id || l.track.as_str() == logo_id)
                    {
                        count += 1;
                        let (width, height) = match l.source {
                            Source::Text(t) => {
                                let style =
                                    yunxin_render_text::core_style::text_style(&t.style, None, 1.);
                                let block = layout(
                                    &mut fonts,
                                    &t.text,
                                    &style,
                                    Fit {
                                        max: t.max_width.map(|k| (k * w) as f32),
                                        balance: false,
                                    },
                                );
                                (block.width as f64, block.height as f64)
                            }
                            Source::Image { .. } => (w.min(h), w.min(h)),
                            _ => panic!(),
                        };
                        let t = l.visual.transform;
                        let (x, y) = (t.x + w / 2., t.y + h / 2.);
                        let (dx, dy) = (width * t.scale_x / 2., height * t.scale_y / 2.);
                        assert!(
                            x - dx >= left * w
                                && x + dx <= (1. - right) * w
                                && y - dy >= top * h
                                && y + dy <= (1. - bottom) * h,
                            "{platform} {} at {time}: {x}±{dx}, {y}±{dy}",
                            l.track
                        );
                    }
                    assert_eq!(count, 2);
                }
            }
        }
    }

    #[test]
    fn user_layers_stay_inside_the_frame_across_aspect_changes() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let app = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let image = d.join("pip.png");
        yunxin_render::harness::write_png(&image, 16, 16, &[255; 16 * 16 * 4]).unwrap();
        let mut fonts = yunxin_engine::cover::fonts_of(&[]);
        for (old_w, old_h) in [(1080u32, 1920u32), (1920, 1080), (1080, 1440)] {
            let mut p = Project::new(old_w, old_h, Default::default());
            p.tracks[0]
                .clips
                .push(Clip::new("video".into(), Source::default(), 0, 0, 4 * SECOND));
            let (ow, oh) = (old_w as f64, old_h as f64);
            let mut words = core::TextContent {
                text: "到店有礼，预约试驾".into(),
                ..Default::default()
            };
            words.style.size = 60.;
            let cases = [
                ("u-text", TrackKind::Text, Source::Text(Box::new(words)), (0., oh * 0.36), 1.),
                ("s1", TrackKind::Sticker, Source::Sticker { name: "star".into() }, (ow * 0.4, -oh * 0.4), 0.2),
                (
                    "0b3f-uuid",
                    TrackKind::Video,
                    Source::Image { path: image.display().to_string() },
                    (-ow * 0.3, oh * 0.3),
                    0.4,
                ),
            ];
            for (id, kind, source, (x, y), scale) in cases {
                let mut track = Track::new(id.into(), kind);
                let mut c = Clip::new(format!("c-{id}").into(), source, 0, 0, 4 * SECOND);
                c.visual.transform = Transform {
                    x,
                    y,
                    scale_x: scale,
                    scale_y: scale,
                    ..Default::default()
                };
                track.clips.push(c);
                p.tracks.push(track);
            }
            for platform in ["douyin", "red", "bili", "moments"] {
                let id = app.store.create(Some("成片"), |_| json!(p)).unwrap().id;
                let got = version(&app, &id, platform, "center", 15, false, "user-layers", None).unwrap();
                assert_eq!(got["layers"], 3);
                let out = app
                    .sessions
                    .snapshot(got["draft"]["id"].as_str().unwrap())
                    .unwrap()
                    .project;
                let (w, h) = (out.stage.width as f64, out.stage.height as f64);
                let mut seen = 0;
                for l in core::layers_at(&out, SECOND) {
                    if l.track.as_str() == "video" || l.track.as_str().is_empty() {
                        continue;
                    }
                    if !["u-text", "s1", "0b3f-uuid"].contains(&l.track.as_str()) {
                        continue;
                    }
                    seen += 1;
                    let (bw, bh) = match l.source {
                        Source::Text(t) => {
                            let style = yunxin_render_text::core_style::text_style(&t.style, None, 1.);
                            let b = layout(
                                &mut fonts,
                                &t.text,
                                &style,
                                Fit { max: t.max_width.map(|k| (k * w) as f32), balance: false },
                            );
                            (b.width as f64, b.height as f64)
                        }
                        _ => (w, h),
                    };
                    let t = l.visual.transform;
                    let (cx, cy) = (t.x + w / 2., t.y + h / 2.);
                    let (dx, dy) = (bw * t.scale_x / 2., bh * t.scale_y / 2.);
                    assert!(
                        cx - dx >= -0.5 && cx + dx <= w + 0.5 && cy - dy >= -0.5 && cy + dy <= h + 0.5,
                        "{old_w}x{old_h} -> {platform} {}: {cx}±{dx}, {cy}±{dy}",
                        l.track
                    );
                }
                assert_eq!(seen, 3);
            }
        }
    }

    #[test]
    fn batch_push_in_is_reframed_for_other_aspects_but_manual_framing_is_kept() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let app = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let image = d.join("photo.png");
        yunxin_render::harness::write_png(&image, 16, 16, &[255; 16 * 16 * 4]).unwrap();
        let mut p = Project::new(1080, 1920, Default::default());
        for (i, id) in [format!("{}0", crate::batch::AUTO_FRAME), "user-zoom".into()].into_iter().enumerate() {
            let mut c = Clip::new(
                id.as_str().into(),
                Source::Image { path: image.display().to_string() },
                i as Us * SECOND,
                0,
                SECOND,
            );
            for (prop, a, b) in [(Prop::X, -46., 46.), (Prop::ScaleX, 1.11, 1.17), (Prop::ScaleY, 1.11, 1.17)] {
                c.keyframes.insert(
                    prop,
                    vec![
                        Keyframe { value: a, ease: core::Ease::EaseInOut, ..Default::default() },
                        Keyframe { at: SECOND, value: b, ..Default::default() },
                    ],
                );
            }
            p.tracks[0].clips.push(c);
        }
        let id = app.store.create(Some("批量"), |_| json!(p)).unwrap().id;
        for platform in ["bili", "red", "douyin"] {
            let got = version(&app, &id, platform, "center", 15, false, "batch-frame", None).unwrap();
            let out = app.sessions.snapshot(got["draft"]["id"].as_str().unwrap()).unwrap().project;
            let (auto, manual) = (&out.tracks[0].clips[0], &out.tracks[0].clips[1]);
            assert!(auto.keyframes.is_empty() && auto.visual.fill == Some(ClipFill::Cover), "{platform}");
            assert_eq!(manual, &p.tracks[0].clips[1], "{platform}");
            assert_eq!(got["preserved"], 1);
            assert_eq!(got["centered"], 1);
        }
    }

    #[test]
    fn platform_copy_ignores_missing_media_in_another_tab() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let app = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let mut p = Project::default();
        p.tracks[0]
            .clips
            .push(Clip::new("main".into(), Source::default(), 0, 0, SECOND));
        let mut other = Project::default();
        other.tracks[0].clips.push(Clip::new(
            "v".into(),
            Source::Image {
                path: "missing.jpg".into(),
            },
            0,
            0,
            SECOND,
        ));
        p.push_timeline("另一个页签", other).unwrap();
        let id = app
            .store
            .create(Some("多条时间线"), |_| json!(p))
            .unwrap()
            .id;
        cancel("before-start");
        let stopped =
            version(&app, &id, "bili", "center", 15, false, "before-start", None).unwrap_err();
        assert_eq!(stopped.code, "cancelled");
        assert_eq!(app.store.list().len(), 1);
        let draft = version(&app, &id, "bili", "center", 15, false, "one-tab", None).unwrap();
        let copy = app
            .sessions
            .snapshot(draft["draft"]["id"].as_str().unwrap())
            .unwrap()
            .project;
        assert!(copy.timelines.is_empty());
        assert_eq!(copy.tracks, p.tracks);
        assert_eq!(
            app.sessions.snapshot(&id).unwrap().project.timelines,
            p.timelines
        );
    }

    #[test]
    fn platform_frame_thumbnail_is_refreshed_but_custom_image_is_kept() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let app = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let mut p = Project::new(1920, 1080, Default::default());
        p.tracks[0].clips.push(Clip::new(
            "main".into(),
            Source::default(),
            0,
            0,
            30 * SECOND,
        ));
        p.cover=Some(serde_json::from_value(json!({"at":21000000,"image":"old.jpg","main":0,"designs":[{"width":1920,"height":1080,"background":{"type":"frame","at":21000000}}]})).unwrap());
        let id = app.store.create(Some("帧封面"), |_| json!(p)).unwrap().id;
        std::fs::write(app.store.dir(&id).unwrap().join("old.jpg"), b"old").unwrap();
        for platform in ["douyin", "moments"] {
            let got = version(&app, &id, platform, "center", 15, false, "frame", None).unwrap();
            let new_id = got["draft"]["id"].as_str().unwrap();
            let copy = app.sessions.snapshot(new_id).unwrap().project;
            let cover = copy.cover.as_ref().unwrap();
            let at = crate::preview::cover_time(&copy);
            assert!(cover.image.is_none() && got["draft"]["cover"].is_null());
            assert_eq!(cover.designs[0].background, CoverBackground::Frame { at });
            assert_eq!(
                at,
                if platform == "moments" {
                    15 * SECOND - 1
                } else {
                    21 * SECOND
                }
            );
            assert!(!app.store.dir(new_id).unwrap().join("old.jpg").exists());
        }
        assert_eq!(app.sessions.snapshot(&id).unwrap().project.cover, p.cover);
        p.cover=Some(serde_json::from_value(json!({"image":"art.jpg","main":0,"designs":[{"width":1080,"height":1080,"background":{"type":"image","path":"art.jpg"}}]})).unwrap());
        let id = app.store.create(Some("自选封面"), |_| json!(p)).unwrap().id;
        std::fs::write(app.store.dir(&id).unwrap().join("art.jpg"), b"art").unwrap();
        let got = version(&app, &id, "moments", "center", 15, false, "still", None).unwrap();
        assert_eq!(
            std::fs::read(got["draft"]["cover"].as_str().unwrap()).unwrap(),
            b"art"
        );
        assert_eq!(
            app.sessions
                .snapshot(got["draft"]["id"].as_str().unwrap())
                .unwrap()
                .project
                .cover,
            p.cover
        );
    }

    #[test]
    fn real_motion_landscape_and_portrait_preview_and_saved_versions_agree() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dirs =
            crate::dirs::Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
        let app = App::new(dirs, root.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let mut p = Project::default();
        for (name, size, pos) in [
            ("wide", "320x180", "x=16+120*t:y=74"),
            ("tall", "180x320", "x=74:y=16+120*t"),
        ] {
            let file = root.join(format!("{name}.mp4"));
            let filter = format!("color=black:s={size}:r=12:d=2[bg];color=white:s=32x32:r=12:d=2[fg];[bg][fg]overlay={pos}:shortest=1");
            assert!(std::process::Command::new(&tools.ffmpeg)
                .args([
                    "-v", "error", "-nostdin", "-f", "lavfi", "-i", &filter, "-pix_fmt", "yuv420p"
                ])
                .arg(&file)
                .status()
                .unwrap()
                .success());
            let mut c = Clip::new(
                name.into(),
                Source::Video {
                    path: file.display().to_string(),
                    duration: Some(2 * SECOND),
                },
                core::duration(&p),
                0,
                2 * SECOND,
            );
            c.speed = Speed::Constant(2.);
            c.visual.adjust.contrast = 0.2;
            p.tracks[0].clips.push(c);
        }
        let mut scaled = p.tracks[0].clips[0].clone();
        scaled.id = "zoom".into();
        scaled.start = core::duration(&p);
        scaled.visual.transform.scale_x = 1.25;
        scaled.visual.transform.scale_y = 1.25;
        p.tracks[0].clips.push(scaled.clone());
        let id = app.store.create(Some("移动"), |_| json!(p)).unwrap().id;
        let gpu = yunxin_render::Gpu::new().is_ok();
        eprintln!("ffmpeg generated both test clips, GPU preview enabled = {gpu}");
        for (platform, idx, prop) in [("douyin", 0, Prop::X), ("bili", 1, Prop::Y)] {
            let preview = version(&app, &id, platform, "follow", 15, true, "motion", None).unwrap();
            assert_eq!(preview["tracked"], 1);
            assert_eq!(preview["centered"], 1);
            assert_eq!(preview["preserved"], 1);
            assert_eq!(app.store.list().len(), if idx == 0 { 1 } else { 2 });
            if gpu {
                assert!(preview["poster"]
                    .as_str()
                    .is_some_and(|x| x.starts_with("data:image/jpeg;base64,/9j/")));
            }
            let v = version(&app, &id, platform, "follow", 15, false, "motion", None).unwrap();
            let copy = app
                .sessions
                .snapshot(v["draft"]["id"].as_str().unwrap())
                .unwrap()
                .project;
            let clip = &copy.tracks[0].clips[idx];
            assert_eq!(copy.tracks[0].clips[2], scaled);
            let keys = &clip.keyframes[&prop];
            assert!(keys[0].value > 0. && keys.last().unwrap().value < 0.);
            assert_eq!(clip.visual.adjust.contrast, 0.2);
            assert_eq!(clip.visual.fill, Some(ClipFill::Cover));
            assert_eq!(clip.visual.transform.scale_x, 1.);
            assert_eq!(clip.len(), SECOND);
            assert_eq!(v["tracked"], preview["tracked"]);
            assert_eq!(v["duration"], preview["duration"]);
        }
        for (mode, fill) in [("fit", ClipFill::Blur), ("center", ClipFill::Cover)] {
            let v = version(&app, &id, "red", mode, 15, false, "motion", None).unwrap();
            let copy = app
                .sessions
                .snapshot(v["draft"]["id"].as_str().unwrap())
                .unwrap()
                .project;
            assert!(copy.tracks[0].clips[..2]
                .iter()
                .all(|c| c.visual.fill.as_ref() == Some(&fill) && c.keyframes.is_empty()));
        }
    }

    #[test]
    fn five_independent_copies_preserve_source_and_manual_framing() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let a = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let mut p = Project::default();
        let mut visual = Clip::new("v".into(), Source::default(), 0, 0, 50 * SECOND);
        visual.visual.transform.x = 120.;
        visual.visual.adjust.brightness = 0.2;
        p.tracks[0].clips.push(visual);
        let mut subs = Track::new("captions".into(), TrackKind::Caption);
        subs.caption_style.as_mut().unwrap().transform.y = 900.;
        for (i, text) in ["春游", "踏青"].into_iter().enumerate() {
            subs.clips.push(Clip::new(
                format!("line{i}").into(),
                Source::Cue(CueContent {
                    text: text.into(),
                    ..Default::default()
                }),
                i as Us * SECOND,
                0,
                SECOND,
            ));
        }
        p.tracks.push(subs);
        let id = a.store.create(Some("春游"), |_| json!(p)).unwrap().id;
        let before = a.store.read(&id).unwrap();
        for platform in ["douyin", "red", "channels", "bili", "moments"] {
            let got = version(&a, &id, platform, "follow", 15, false, "copies", None).unwrap();
            let new_id = got["draft"]["id"].as_str().unwrap();
            assert_ne!(new_id, id);
            let copy = a.sessions.snapshot(new_id).unwrap().project;
            assert_eq!(
                (copy.stage.width, copy.stage.height),
                target(platform).unwrap().size
            );
            assert_eq!(copy.tracks[0].clips[0].visual, p.tracks[0].clips[0].visual);
            assert_eq!(
                core::duration(&copy),
                if platform == "moments" {
                    15 * SECOND
                } else {
                    50 * SECOND
                }
            );
            assert_eq!(got["preserved"], 1);
            assert_eq!(got["captions"], 2);
            assert!(copy.tracks[1]
                .clips
                .iter()
                .all(|c| c.caption_style.is_none()));
            assert!(copy.tracks[1]
                .caption_style
                .as_ref()
                .unwrap()
                .max_width
                .is_some());
        }
        assert!(version(&a, &id, "other", "center", 15, false, "copies", None).is_err());
        assert!(version(&a, &id, "red", "invalid", 15, false, "copies", None).is_err());
        assert!(version(&a, &id, "moments", "fit", 0, false, "copies", None).is_err());
        let stale = version(&a, &id, "red", "follow", 15, false, "stale", Some(99)).unwrap_err();
        assert_eq!(stale.code, "stale");
        assert_eq!(a.store.read(&id).unwrap(), before);
        assert_eq!(a.store.list().len(), 6);
    }

    #[test]
    fn shot_and_static_frames_do_not_trigger_motion() {
        let prev = vec![0; 4 * 100 * 100];
        let mut pixels = prev.clone();
        assert_eq!(motion(&prev, &pixels, 100), None);
        pixels.fill(250);
        assert_eq!(motion(&prev, &pixels, 100), None);
        pixels.fill(0);
        for row in 10..30 {
            pixels[(row * 100 + 70) * 4..(row * 100 + 90) * 4].fill(240);
        }
        assert_eq!(motion(&prev, &pixels, 100), Some((0.8, 0.2)));
    }

    #[test]
    fn real_face_track_uses_source_time_and_respects_mirroring() {
        let mut c = Clip::new(
            "c".into(),
            Source::Video {
                path: "v.mp4".into(),
                duration: None,
            },
            0,
            SECOND,
            2 * SECOND,
        );
        c.reverse = true;
        c.speed = Speed::Constant(2.);
        c.face_mask = Some(FaceMask {
            from: SECOND,
            fps: 4.,
            faces: true,
            frames: [0.0, 0.2, 0.6, 0.8]
                .into_iter()
                .map(|x| {
                    vec![MaskRegion {
                        x,
                        y: 0.2,
                        w: 0.2,
                        h: 0.2,
                        oval: true,
                    }]
                })
                .collect(),
            ..Default::default()
        });
        let keys = face_keys(&c, Path::new("."));
        assert_eq!(keys.len(), 4);
        assert!(!custom(&c));
        assert!(follow(&mut c, (1920, 1080), (1080, 1920), keys.clone()));
        assert!(custom(&c));
        let xs = &c.keyframes[&Prop::X];
        assert_eq!(xs[0].at, SECOND);
        assert!(xs[0].value > 0. && xs[3].value < 0.);
        assert!(xs
            .iter()
            .all(|k| k.value.abs() <= (1920. * 1920. / 1080. - 1080.) / 2. + 1e-6));
        assert!(!c.keyframes.contains_key(&Prop::Y));
        c.visual.transform.flip_h = true;
        follow(&mut c, (1920, 1080), (1080, 1920), keys);
        assert!(c.keyframes[&Prop::X][0].value < 0.);
        assert!(c.face_mask.is_some());
    }

    #[test]
    fn short_version_trims_reversed_video_cues_and_cover_or_rejects_locked_tracks() {
        let mut p = Project::default();
        let mut v = Clip::new(
            "v".into(),
            Source::Video {
                path: "test.mp4".into(),
                duration: None,
            },
            0,
            0,
            40 * SECOND,
        );
        v.speed = Speed::Constant(2.);
        v.reverse = true;
        p.tracks[0].clips.push(v);
        p.cover = Some(core::Cover {
            at: Some(19 * SECOND),
            ..Default::default()
        });
        let mut subs = Track::new("sub".into(), TrackKind::Caption);
        subs.clips.push(Clip::new(
            "s".into(),
            Source::Cue(CueContent::default()),
            14 * SECOND,
            0,
            10 * SECOND,
        ));
        subs.locked = true;
        p.tracks.push(subs);
        assert!(shorten(&mut p, 15 * SECOND).is_err());
        assert_eq!(core::duration(&p), 20 * SECOND);
        p.tracks[1].locked = false;
        shorten(&mut p, 15 * SECOND).unwrap();
        assert_eq!(p.tracks[0].clips[0].src_in, 10 * SECOND);
        assert_eq!(p.tracks[1].clips[0].end(), 15 * SECOND);
        assert!(p.cover.unwrap().at.unwrap() < 15 * SECOND);
    }

    #[test]
    fn safe_area_handles_bilingual_overrides_and_position_keys() {
        let mut fonts = FontLib::new();
        fonts.load_system();
        let mut c = Clip::new(
            "c".into(),
            Source::Cue(CueContent {
                text: "横竖屏切换时，双语字幕仍然保留".into(),
                second: Some("Both lines remain editable".into()),
                ..Default::default()
            }),
            0,
            0,
            SECOND,
        );
        let orig = c.source.clone();
        c.visual.transform.y = 925.;
        c.keyframes.insert(
            Prop::X,
            vec![Keyframe {
                value: 800.,
                ..Default::default()
            }],
        );
        let mut style = core::CaptionStyle::default();
        style.text.size = 72.;
        c.caption_style = Some(style);
        place_caption(
            &mut c,
            &Default::default(),
            &target("douyin").unwrap(),
            (1080, 1920),
            &mut fonts,
        );
        let s = c.caption_style.unwrap();
        assert!(s.max_width.unwrap() < 0.75);
        assert_eq!(s.text.size, 72.);
        assert!(c.visual.transform.y < 1920. * 0.26);
        assert!(c.keyframes[&Prop::X][0].value < 1080. * 0.32);
        assert_eq!(c.source, orig);
    }

    #[test]
    fn cancelling_a_preview_does_not_cancel_the_next_run() {
        let one = Run::start("preview-one").unwrap();
        let two = Run::start("preview-two").unwrap();
        cancel("preview-one");
        assert!(Run::start("preview-one").is_err());
        assert_eq!(one.check().unwrap_err().code, "cancelled");
        assert!(two.check().is_ok());
    }

    #[test]
    fn poster_blocks_masked_clip_that_fails_still_gate() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let dirs = crate::dirs::Dirs::new(d.join("data"), d.join("cache"), &d.join("movies"));
        let a = App::new(dirs, d.join("exe"), false, None, Arc::new(|_, _| {})).unwrap();
        let draft_dir = d.join("draft");
        std::fs::create_dir_all(&draft_dir).unwrap();
        let mut p = Project::new(360, 640, core::Fps::new(10, 1));
        let plain = Clip::new(
            core::Id::from("plain"),
            Source::Solid { color: core::Color([40, 120, 200, 255]) },
            0,
            0,
            SECOND,
        );
        p.tracks[0].clips.push(plain);
        assert!(poster(&a, &p, &draft_dir).is_some_and(|s| s.starts_with("data:image/jpeg;base64,")));

        p.tracks[0].clips[0].face_mask = Some(FaceMask {
            from: 0,
            fps: 10.0,
            cell: 0.05,
            frames: vec![vec![]; 10],
            ok: true,
            leaks: vec![],
            faces: true,
            picks: vec![],
        });
        assert!(poster(&a, &p, &draft_dir).is_none());
    }
}

#[cfg(test)]
mod props_shell_data {
    use super::*;
    use yunxin_core::Id;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Rng {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
        fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
            &v[self.below(v.len() as u64) as usize]
        }
    }

    #[test]
    fn placed_layers_stay_inside_the_frame_for_every_platform_and_old_canvas() {
        let platforms = ["douyin", "red", "channels", "bili", "moments"];
        let olds = [(1080, 1920), (1920, 1080), (1080, 1440), (720, 1280), (1, 1), (4000, 100), (1080, 1080)];
        let mut r = Rng::new(207);
        for case in 0..30_000 {
            let base = target(*r.pick(&platforms)).unwrap();
            let user = r.below(2) == 0;
            let tg = if user { Target { safe: [0; 4], ..base } } else { base };
            let old = *r.pick(&olds);
            let span = |r: &mut Rng, n: u32| (r.unit() * 6.0 - 3.0) * n as f64;
            let scale = |r: &mut Rng| 0.001 + r.unit() * 5.0;
            let mut c = Clip::new(Id("x".into()), Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
            let mut t = Transform {
                x: if case == 0 { 0.0 } else { span(&mut r, old.0) },
                y: if case == 0 { 700.0 } else { span(&mut r, old.1) },
                scale_x: scale(&mut r),
                scale_y: scale(&mut r),
                rotation: if r.below(3) == 0 { r.unit() * 360.0 - 180.0 } else { 0.0 },
                ..Default::default()
            };
            for prop in [Prop::X, Prop::Y, Prop::ScaleX, Prop::ScaleY, Prop::Rotation] {
                if r.below(3) == 0 {
                    let keys = (0..1 + r.below(3))
                        .map(|i| Keyframe {
                            at: i as i64 * 100_000,
                            value: match prop {
                                Prop::X => span(&mut r, old.0),
                                Prop::Y => span(&mut r, old.1),
                                Prop::Rotation => r.unit() * 90.0,
                                _ => scale(&mut r),
                            },
                            ..Default::default()
                        })
                        .collect();
                    c.keyframes.insert(prop, keys);
                }
            }
            let size = if r.below(2) == 0 {
                (tg.size.0 as f64, tg.size.1 as f64)
            } else {
                (0.5 + r.unit() * 3.0 * tg.size.0 as f64, 0.5 + r.unit() * 3.0 * tg.size.1 as f64)
            };
            let before = (peak_scale(&c, &t), t.scale_x / t.scale_y);
            let input = format!("第 {case} 组：平台 {} 用户层 {user} 旧画幅 {old:?} 框 {size:?} 变换 {t:?} 关键帧 {:?}", tg.name, c.keyframes);
            place_box(&mut c, &mut t, &tg, old, size);
            let [top, right, bottom, left] = tg.safe.map(|x| x as f64 / 100.);
            let (w, h) = (tg.size.0 as f64, tg.size.1 as f64);
            let (room_w, room_h) = (w * (0.96 - left - right), h * (0.96 - top - bottom));
            let (cx, cy) = (w * (left - right) / 2., h * (top - bottom) / 2.);
            let (sx, sy) = peak_scale(&c, &t);
            let (mut tw, mut th) = (size.0 * sx, size.1 * sy);
            if t.rotation != 0. || c.keyframes.contains_key(&Prop::Rotation) {
                let d = tw.hypot(th);
                (tw, th) = (d, d);
            }
            let eps = 1e-6 * (1.0 + w + h);
            assert!(tw <= room_w.max(tw.min(1.0)) + eps && th <= room_h.max(th.min(1.0)) + eps, "{input}：框 {tw}×{th} 比可用的 {room_w}×{room_h} 大");
            let xs = std::iter::once(t.x).chain(c.keyframes.get(&Prop::X).into_iter().flatten().map(|k| k.value));
            for x in xs {
                assert!((x - cx).abs() + tw / 2.0 <= room_w / 2.0 + eps, "{input}：x={x} 出了画面");
            }
            let ys = std::iter::once(t.y).chain(c.keyframes.get(&Prop::Y).into_iter().flatten().map(|k| k.value));
            for y in ys {
                assert!((y - cy).abs() + th / 2.0 <= room_h / 2.0 + eps, "{input}：y={y} 出了画面");
            }
            assert!(sx <= before.0 .0 * (1.0 + 1e-12) && sy <= before.0 .1 * (1.0 + 1e-12), "{input}：放大了");
            assert!((t.scale_x / t.scale_y - before.1).abs() <= 1e-9 * before.1.max(1.0), "{input}：宽高比变了");
        }
    }

    #[test]
    fn batch_push_in_is_always_reframed_and_manual_framing_is_always_kept() {
        let props = [Prop::X, Prop::Y, Prop::ScaleX, Prop::ScaleY, Prop::Rotation, Prop::CropLeft, Prop::Opacity];
        let mut n = 0;
        for marker in [true, false] {
            for cropped in [false, true] {
                for filled in [false, true] {
                    for tbits in 0u32..32 {
                        for kbits in 0u32..128 {
                            n += 1;
                            let id = if marker { format!("{}{n}", crate::batch::AUTO_FRAME) } else { format!("user{n}") };
                            let mut c = Clip::new(Id(id), Source::Image { path: "a.png".into() }, 0, 0, 1_000_000);
                            if cropped {
                                c.visual.crop = Crop { left: 0.1, ..Default::default() };
                            }
                            if filled {
                                c.visual.fill = Some(ClipFill::Cover);
                            }
                            let t = &mut c.visual.transform;
                            for (bit, set) in [
                                (0, &mut t.x as &mut f64, 12.0),
                                (1, &mut t.y, -8.0),
                                (2, &mut t.scale_x, 1.2),
                                (3, &mut t.scale_y, 0.9),
                                (4, &mut t.rotation, 5.0),
                            ]
                            .map(|(b, f, v)| (b, (f, v)))
                            {
                                if tbits & (1 << bit) != 0 {
                                    *set.0 = set.1;
                                }
                            }
                            for (i, p) in props.iter().enumerate() {
                                if kbits & (1 << i) != 0 {
                                    c.keyframes.insert(*p, vec![Keyframe { at: 0, value: 1.1, ..Default::default() }]);
                                }
                            }
                            assert!(!auto_framed(std::slice::from_ref(&c), 0));
                            let only_push_in = kbits == 0b1101;
                            if only_push_in {
                                for (prop, a, b) in [(Prop::X, -46., 46.), (Prop::ScaleX, 1.11, 1.17), (Prop::ScaleY, 1.11, 1.17)] {
                                    let (a, b) = if n % 2 == 0 { (a, b) } else { (b, a) };
                                    c.keyframes.insert(prop, vec![
                                        Keyframe { at: 0, value: a, ease: core::Ease::EaseInOut },
                                        Keyframe { at: SECOND, value: b, ..Default::default() },
                                    ]);
                                }
                            }
                            let untouched = !cropped && !filled && tbits == 0;
                            let pure_auto = marker && untouched && only_push_in;
                            let manual = cropped || filled || tbits != 0 || kbits & 0b011_1111 != 0;
                            let mut after = c.clone();
                            if auto_framed(std::slice::from_ref(&after), 0) {
                                for p in [Prop::X, Prop::Y, Prop::ScaleX, Prop::ScaleY] {
                                    after.keyframes.remove(&p);
                                }
                                after.visual.corner_radius = 0.;
                            }
                            let reframed = !custom(&after);
                            let input = format!("标记 {marker} 裁 {cropped} 填 {filled} 变换位 {tbits:05b} 关键帧位 {kbits:07b}");
                            assert_eq!(auto_framed(std::slice::from_ref(&c), 0), pure_auto, "{input}");
                            if pure_auto {
                                assert!(reframed, "{input}：批量成片的推拉没重新取景");
                            } else if manual {
                                assert!(!reframed, "{input}：手动构图被重新取景了");
                            } else {
                                assert!(reframed, "{input}：什么都没动的片段没重新取景");
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(n, 32_768);
    }
}
