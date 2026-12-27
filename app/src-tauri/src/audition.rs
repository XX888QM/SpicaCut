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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn filter() -> Vec<Op> {
        serde_json::from_value(json!([{"op":"set","clip":"c1","path":"/visual/filter","value":{"name":"ink","intensity":1}}])).unwrap()
    }

    #[test]
    fn sample_boundaries_and_operation_allowlist() {
        for times in [
            &[][..],
            &[-1],
            &[0, 0],
            &[100, 50],
            &[0, 2_000_001],
            &[0, i64::MAX],
        ] {
            assert!(!valid(&filter(), times, false));
        }
        assert!(valid(&filter(), &[0, 2_000_000], false));
        assert!(!valid(&filter(), &(0..9).collect::<Vec<_>>(), true));
        assert!(!valid(&filter(), &(0..17).collect::<Vec<_>>(), false));
        assert!(!valid(&[], &[0], true));
        let op: Op =
            serde_json::from_value(json!({"op":"set","clip":"c1","path":"/disabled","value":true}))
                .unwrap();
        assert!(!valid(&[op], &[0], true));
    }

    #[test]
    fn video_with_filter_and_effect_moves_without_changing_history() {
        let Ok(tools) = yunxin_media::Tools::locate(None) else {
            eprintln!("未找到视频解码工具");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dirs =
            crate::dirs::Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
        let app = App::new(
            dirs,
            root.join("exe"),
            false,
            None,
            Arc::new(|_: &str, _| {}),
        )
        .unwrap();
        let draft = app.store.create(Some("试看"), crate::new_project).unwrap();
        let id = &draft.id;
        let run = |token: &str, ops| {
            render(&app, id, token.to_owned(), ops, vec![0, 400_000], true).unwrap()
        };
        cancel("abandoned");
        assert!(run("abandoned", filter()).is_empty());
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=240x120:rate=25:duration=1",
                "-pix_fmt",
                "yuv420p"
            ])
            .arg(app.store.dir(id).unwrap().join("sample.mp4"))
            .status()
            .unwrap()
            .success());
        let Ok(pv) = crate::preview::Preview::new(app.emit.clone(), tools, &[]) else {
            eprintln!("预览显卡不可用");
            return;
        };
        assert!(app.preview.set(Arc::new(pv)).is_ok());
        let doc = json!({"version":1,"stage":{"width":240,"height":120,"fps":{"num":25,"den":1}},
            "tracks":[{"id":"v1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_out":1000000,"source":{"type":"video","path":"sample.mp4"}}]}]});
        app.store.write(id, &doc).unwrap();
        let before = app.sessions.open(id).unwrap();
        let effect = serde_json::from_value(json!([
            {"op":"add_track","kind":"effect","id":"fx"},
            {"op":"add_clip","track":"fx","clip":{"name":"shake","start":0,"src_out":3000000,"source":{"type":"effect","name":"shake"}}}
        ])).unwrap();
        let filtered = run("filter", filter());
        let moved = run("effect", effect);
        for frames in [&filtered, &moved] {
            assert_eq!(frames.len(), 2);
            assert!(frames
                .iter()
                .all(|f| f.starts_with("data:image/png;base64,")));
            assert!(frames[0] != frames[1]);
        }
        let path = root.join("check.png");
        std::fs::write(
            &path,
            base64::engine::general_purpose::STANDARD
                .decode(filtered[0].split_once(',').unwrap().1)
                .unwrap(),
        )
        .unwrap();
        let (w, h, pixels) = yunxin_render::harness::read_png(&path).unwrap();
        assert_eq!((w, h), (160, 80));
        assert!(pixels
            .chunks_exact(4)
            .all(|px| px[0].abs_diff(px[1]) < 3 && px[1].abs_diff(px[2]) < 3));
        let after = app.sessions.open(id).unwrap();
        assert_eq!(before.project, after.project);
        assert_eq!(before.revision, after.revision);
        assert!(!after.can_undo);
        assert_eq!(app.store.read(id).unwrap(), doc);
        let still = app
            .store
            .create(Some("静态图片"), crate::new_project)
            .unwrap();
        let mut image = doc;
        image["tracks"][0]["clips"][0]["source"] = json!({"type":"image","path":path});
        app.store.write(&still.id, &image).unwrap();
        let frames = render(
            &app,
            &still.id,
            "still".into(),
            filter(),
            vec![0, 400_000],
            false,
        )
        .unwrap();
        assert_eq!(frames.len(), 1);
    }
}
