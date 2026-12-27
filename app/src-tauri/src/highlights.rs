use crate::error::{CmdError, Res};
use crate::projects::{ProjectInfo, PROJECT_FILE};
use crate::App;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use yunxin_core::{self as core, Clip, Cover, CueInput, Op, Project, Source, Track, TrackKind, Us, SECOND};
use yunxin_engine::{Reply, Session};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    revision: u64,
    start: Us,
    end: Us,
    title: String,
    cues: Vec<Line>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    start: Us,
    end: Us,
    text: String,
}

fn picture_end(p: &Project) -> Us {
    p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden)
        .flat_map(|t| &t.clips).filter(|c| !c.disabled).map(Clip::end).max().unwrap_or(0)
}

pub(crate) fn listen(s: &mut Session, missing: bool, r: &core::Reporter) -> Res<Reply> {
    r.check()?;
    let total = picture_end(s.project());
    let silent = || Reply::new(vec![], json!({"state":"silent"}));
    let mut sources = s.project().tracks.iter().filter(|t| core::query::track_audible(s.project(), t))
        .flat_map(|t| &t.clips).filter(|c| c.source.has_audio() && !c.disabled && !c.audio.muted && c.audio.volume > 0.0 && c.start < total);
    let Some(first) = sources.next() else { return Ok(silent()) };
    if sources.next().is_none() && first.start == 0 && first.src_in == 0 && first.src_out == total
        && first.source.duration() == Some(total) && first.speed.is_normal() && !first.reverse
        && first.audio == Default::default() && !first.keyframes.contains_key(&core::Prop::Volume)
        && matches!(first.source, Source::Video { .. } | Source::Audio { stream: None | Some(0), .. })
        && s.project().tracks.iter().flat_map(|t| &t.clips).filter(|c| c.source.has_audio()).count() == 1
    {
        if let Ok(cached) = s.read_talk(Some(first.id.as_str())) {
            if cached.data["state"] == "ready" && cached.data["src"].as_str() == first.source.path() {
                return Ok(Reply::new(vec![], json!({"state":"ready","lines":cached.data["lines"]})));
            }
        }
    }
    if missing {
        return Ok(Reply::new(vec![], json!({"state":"missing"})));
    }
    let tmp = tempfile::tempdir()?;
    let wav = tmp.path().join("timeline.wav");
    if !mix(s, total, &wav, r)? { return Ok(silent()); }
    r.check()?;
    let mut local = Session::blank(tmp.path(), "拆条听写", s.config.clone());
    let mut track = Track::new("speech".into(), TrackKind::Audio);
    let source = Source::Audio { path: "timeline.wav".into(), duration: Some(total), stream: None };
    track.clips.push(Clip::new("mix".into(), source, 0, 0, total));
    local.editor.project.tracks.push(track);
    let reply = local.listen(Some("mix"), false, r)?;
    r.check()?;
    Ok(Reply::new(vec![], json!({"state":"ready","lines":reply.data["lines"]})))
}

fn mix(s: &Session, total: Us, out: &Path, r: &core::Reporter) -> Res<bool> {
    use std::io::{Seek, Write};
    const RATE: u32 = yunxin_export::SAMPLE_RATE;
    let frames = |us: Us| us.saturating_mul(RATE as i64) / SECOND;
    let bytes = u32::try_from(frames(total) * 2).ok().filter(|n| *n <= u32::MAX - 36)
        .ok_or_else(|| CmdError::invalid("音频过长，请缩短时间线后再听写"))?;
    let mut header = crate::record::wav(&[], RATE);
    header[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    header[40..44].copy_from_slice(&bytes.to_le_bytes());
    let mut file = std::fs::File::create_new(out)?;
    file.write_all(&header)?;
    let tools = s.tools()?;
    let mut cache = yunxin_export::AudioCache::default();
    let mut sound = false;
    for from in (0..total).step_by((30 * SECOND) as usize) {
        r.check()?;
        let to = total.min(from + 30 * SECOND);
        let p = crate::preflight::audio_window(s.project(), from, to)
            .ok_or_else(|| CmdError::invalid("这一段声音轨过于复杂，请先导入字幕或手动选段"))?;
        let mut mixer = yunxin_export::build_mixer_cached(&tools, &p, &s.dir, &mut cache)
            .map_err(|_| CmdError::invalid("当前时间线无法混音，请检查音频素材或手动选段"))?;
        let mut samples = vec![0.0; (frames(to) - frames(from)) as usize * 2];
        mixer.render(frames(from), &mut samples);
        let mono: Vec<f32> = samples.chunks_exact(2).map(|stereo| (stereo[0] + stereo[1]) * 0.5).collect();
        sound |= mono.iter().any(|v| v.abs() > 0.0001);
        file.write_all(&crate::record::wav(&mono, RATE)[header.len()..])?;
        r.report("混音", to as u64, total as u64, "");
    }
    if file.stream_position()? != bytes as u64 + header.len() as u64 {
        return Err(CmdError::new("io", "混音文件没有写完整"));
    }
    Ok(sound)
}

pub fn create(app: &App, id: &str, cut: Cut) -> Res<ProjectInfo> {
    let snapshot = app.sessions.snapshot(id)?;
    if snapshot.revision != cut.revision {
        return Err(CmdError::busy("原草稿已变动，请重新打开长视频拆条再选片段"));
    }
    let p = excerpt(snapshot.project, cut)?;
    save_copy(app, id, &p)
}

pub(crate) fn detach_current(p: &mut Project) {
    p.timelines.clear();
    detach(&mut p.tracks);
}

fn detach(tracks: &mut [Track]) {
    for c in tracks.iter_mut().flat_map(|t| &mut t.clips) {
        c.timeline = None;
        if let Source::Compound { tracks } = &mut c.source {
            detach(tracks);
        }
    }
}

fn excerpt(mut p: Project, cut: Cut) -> Res<Project> {
    let Cut { start, end, title, cues, .. } = cut;
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 80 || title.chars().any(char::is_control) {
        return Err(CmdError::invalid("请填写 1–80 个字的短片标题"));
    }
    if start < 0 || end <= start || end > picture_end(&p) || !(SECOND..=120 * SECOND).contains(&(end - start)) {
        return Err(CmdError::invalid("短片要在原片范围里，时长 1–120 秒"));
    }
    if cues.len() > 1000 {
        return Err(CmdError::invalid("这段的听写行数过多"));
    }
    detach_current(&mut p);
    p.markers.retain(|m| m.at >= start && m.at < end);
    p.name = title.to_owned();
    p.cover = None;
    let locks: Vec<_> = p.tracks.iter_mut().map(|t| std::mem::take(&mut t.locked)).collect();
    let last = p.tracks.iter().flat_map(|t| &t.clips).map(Clip::end).max().unwrap_or(0);
    let mut ops = vec![];
    if end < last {
        ops.push(Op::CutRange { start: end, end: last });
    }
    if start > 0 {
        ops.push(Op::CutRange { start: 0, end: start });
    }
    p = core::apply(&p, &ops)?.project;
    for (t, locked) in p.tracks.iter_mut().zip(locks) {
        t.locked = locked;
    }
    let first = p.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden)
        .flat_map(|t| &t.clips).filter(|c| !c.disabled).min_by_key(|c| c.start)
        .ok_or_else(|| CmdError::invalid("这一段没有可见画面，请调整起止时间"))?;
    let at = first.start + (first.len() / 2).min(700_000);
    let title_start = first.start;
    p.cover = Some(Cover { at: Some(at), ..Default::default() });
    let mut ops = Vec::new();
    let track_id = |prefix: &str| core::Id((1..).map(|n| format!("{prefix}{n}")).find(|id| !p.id_taken(id)).unwrap());
    if !cues.is_empty() {
        let mut lines = Vec::with_capacity(cues.len());
        let mut prev = start;
        for line in cues {
            if line.start < prev || line.end <= line.start || line.end > end || line.text.trim().is_empty() || line.text.len() > 4096 {
                return Err(CmdError::invalid("听写字幕为空、重叠或超出所选片段"));
            }
            prev = line.end;
            lines.push(CueInput { start: line.start - start, end: line.end - start, text: line.text, ..Default::default() });
        }
        let has_captions = p.tracks.iter().filter(|t| t.kind == TrackKind::Caption && !t.hidden)
            .flat_map(|t| &t.clips).any(|c| !c.disabled && matches!(&c.source, Source::Cue(cue) if !cue.text.trim().is_empty()));
        if !has_captions {
            let id = track_id("transcript");
            ops.push(Op::AddTrack { kind: TrackKind::Caption, at: None, name: yunxin_engine::koubo::CAPTION_TRACK.into(), id: Some(id.clone()) });
            ops.push(Op::SetCues { track: id, cues: lines });
        }
    }
    let id = track_id("heading");
    let mut style = core::CaptionStyle::default().text;
    style.size = (0.08 * p.stage.width.min(p.stage.height) as f64).min(1.55 * p.stage.width as f64 / title.chars().count() as f64);
    let mut clip = Clip {
        source: Source::Text(Box::new(core::TextContent { text: title.into(), style, max_width: Some(0.88), ..Default::default() })),
        start: title_start,
        src_out: (core::duration(&p) - title_start).min(2_500_000),
        ..Default::default()
    };
    clip.visual.transform.y = -0.30 * p.stage.height as f64;
    ops.push(Op::AddTrack { kind: TrackKind::Text, at: None, name: "短片标题".into(), id: Some(id.clone()) });
    ops.push(Op::AddClip { track: id, clip });
    Ok(core::apply(&p, &ops)?.project)
}

pub(crate) fn save_copy(app: &App, source: &str, p: &Project) -> Res<ProjectInfo> {
    save_copy_checked(app, source, p, || Ok(()))
}

pub(crate) fn save_copy_checked(app: &App, source: &str, p: &Project, check: impl Fn() -> Res<()>) -> Res<ProjectInfo> {
    check()?;
    let _changing = app.store.changing()?;
    let _bin = app.media.lock();
    let from = app.store.dir(source)?;
    if !from.join(PROJECT_FILE).is_file() || from.is_symlink() {
        return Err(CmdError::not_found("原草稿已移走，请重新选择"));
    }
    let root = from.canonicalize()?;
    let mut doc = serde_json::to_value(p)?;
    let mut used = BTreeMap::new();
    crate::pack::each_resource(&mut doc, "", &mut |s| {
        used.insert(from.join(s), PathBuf::new());
        None
    });
    let to = app.store.fresh_dir()?;
    let result = (|| {
        let id = to.file_name().and_then(|n| n.to_str()).ok_or_else(|| CmdError::invalid("新草稿编号无效"))?;
        for (file, dest) in &mut used {
            check()?;
            let rel = match file.strip_prefix(&from) {
                Ok(rel) => {
                    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
                        return Err(CmdError::invalid("草稿内的素材路径越界，请检查素材链接"));
                    }
                    if (rel.starts_with(".yunxin/matte") || rel.starts_with(yunxin_core::faces::FACES_DIR))
                        && matches!(file.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
                    {
                        *dest = to.join(rel);
                        continue;
                    }
                    Some(rel)
                }
                Err(_) => None,
            };
            let real = file.canonicalize().ok().filter(|f| f.is_file())
                .ok_or_else(|| CmdError::not_found("短片引用的素材找不到了，请在原草稿里找回后重试"))?;
            let Some(rel) = rel else {
                *dest = file.clone();
                continue;
            };
            if !real.starts_with(&root) {
                return Err(CmdError::invalid("草稿内的素材路径越界，请检查素材链接"));
            }
            *dest = to.join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(real, dest)?;
        }
        crate::pack::each_resource(&mut doc, "", &mut |s| {
            Path::new(s).is_absolute().then(|| used[Path::new(s)].to_string_lossy().into_owned())
        });
        let mut media = app.media.list(source)?;
        media.retain_mut(|m| {
            if let Some(dest) = used.get(&from.join(&m.path)).filter(|d| d.is_file()) {
                m.path = dest.to_string_lossy().into_owned();
                true
            } else {
                false
            }
        });
        app.media.save(id, &media)?;
        let json = serde_json::to_string_pretty(&doc)?;
        Project::from_json(&json)?;
        check()?;
        crate::dirs::write_atomic(&to.join(PROJECT_FILE), json.as_bytes())?;
        app.store.info(id)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&to);
    }
    result
}
