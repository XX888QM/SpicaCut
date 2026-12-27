use crate::error::{CmdError, Res};
use crate::App;
use base64::Engine as _;
use std::collections::VecDeque;
use std::sync::Mutex;
use yunxin_core::{Op, Source, TrackKind};
use yunxin_preview::{FrameSource, ProjectSource, Want};

static WORKER: Mutex<()> = Mutex::new(());
static CANCELLED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn cancel(token: &str) {
    if token.is_empty() || token.len() > 64 {
        return;
    }
    let mut tokens = CANCELLED.lock().unwrap_or_else(|e| e.into_inner());
    if tokens.len() == 32 {
        tokens.pop_front();
    }
    tokens.push_back(token.to_owned());
}

fn valid(ops: &[Op], times: &[i64], small: bool) -> bool {
    let allowed = match ops {
        [Op::Set { path, .. }] => path == "/visual/filter",
        [Op::AddClip { clip, .. }]
        | [Op::AddTrack {
            kind: TrackKind::Effect,
            ..
        }, Op::AddClip { clip, .. }] => {
            matches!(clip.source, Source::Effect { .. })
        }
        _ => false,
    };
    allowed
        && !times.is_empty()
        && times.len() <= if small { 8 } else { 16 }
        && times[0] >= 0
        && times.windows(2).all(|p| p[0] < p[1])
        && times[times.len() - 1] - times[0] <= 2_000_000
}

fn frame_url(
    pv: &crate::preview::Preview,
    source: &ProjectSource,
    at: i64,
    long: u32,
) -> Res<String> {
    let error = |e: String| CmdError::new("preview", e);
    let frame = source.frame_at(at, Want::Play, long, long).map_err(error)?;
    if let Some(e) = source.last_error() {
        return Err(error(e));
    }
    let rgba = match frame.texture.as_ref() {
        Some(texture) => yunxin_preview::read_rgba(&pv.ctx, texture),
        None => frame.rgba.clone(),
    };
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .map_err(|e| error(e.to_string()))?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

pub fn render(
    app: &App,
    id: &str,
    token: String,
    ops: Vec<Op>,
    times: Vec<i64>,
    small: bool,
) -> Res<Vec<String>> {
    if token.is_empty() || token.len() > 64 || !valid(&ops, &times, small) {
        return Err(CmdError::invalid("试用参数无效"));
    }
    let stopped = || {
        CANCELLED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&token)
    };
    let _worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if stopped() {
        return Ok(vec![]);
    }
    let pv = app
        .preview
        .get()
        .ok_or_else(|| CmdError::not_ready("预览还没准备好"))?;
    let project = yunxin_core::apply(&app.sessions.project(id)?, &ops)?.project;
    let end = *times.last().unwrap();
    if end >= yunxin_core::duration(&project)
        || !project.tracks.iter().any(|track| {
            track.kind == TrackKind::Video
                && !track.hidden
                && track
                    .clips
                    .iter()
                    .any(|c| !c.disabled && c.start <= times[0] && end < c.end())
        })
    {
        return Err(CmdError::invalid("请把播放头移到可见的视频或图片上"));
    }
    if stopped() {
        return Ok(vec![]);
    }
    let fonts = pv.font_dirs.clone();
    let source = ProjectSource::new(&pv.ctx, pv.tools.clone(), move || {
        crate::preview::fonts(&fonts)
    });
    source.set_project(project, Some(&app.store.dir(id)?));
    let mut frames = Vec::with_capacity(times.len());
    for at in times {
        if stopped() {
            return Ok(vec![]);
        }
        match frame_url(pv, &source, at, if small { 160 } else { 448 }) {
            Ok(url) => frames.push(url),
            Err(_) if !frames.is_empty() => {
                frames.truncate(1);
                break;
            }
            Err(e) => return Err(e),
        }
    }
    if frames.windows(2).all(|pair| pair[0] == pair[1]) {
        frames.truncate(1);
    }
    Ok(if stopped() { vec![] } else { frames })
}
