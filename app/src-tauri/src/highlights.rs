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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::Arc};

    fn fixture(base: &Path) -> (App, String, PathBuf) {
        let dirs = crate::dirs::Dirs::new(base.join("data"), base.join("cache"), &base.join("movies"));
        let app = App::new(dirs, base.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
        let id = app.store.create(Some("原片"), crate::new_project).unwrap().id;
        let root = app.store.dir(&id).unwrap();
        let mut p = Project::load(root.join(PROJECT_FILE)).unwrap();
        fs::create_dir_all(root.join(".yunxin/faces")).unwrap();
        for name in ["shot.mp4", "matte.mp4", "unused.mp4", ".yunxin/faces/points.json", "chat.json"] {
            fs::write(root.join(name), b"data").unwrap();
        }
        p.tracks[0].locked = true;
        p.tracks[0].clips.push(Clip {
            id: "shot".into(), src_in: SECOND, src_out: 121 * SECOND,
            source: Source::Video { path: root.join("shot.mp4").display().to_string(), duration: None },
            face_points: Some(".yunxin/faces/points.json".into()),
            matte: vec![core::MattePart { from: 0, to: 121 * SECOND, file: "matte.mp4".into() }],
            ..Default::default()
        });
        p.save(root.join(PROJECT_FILE)).unwrap();
        (app, id, root)
    }

    fn cut() -> Cut {
        Cut {
            revision: 0, start: 10 * SECOND, end: 25 * SECOND, title: "话题".into(),
            cues: vec![Line { start: 11 * SECOND, end: 15 * SECOND, text: "第一句".into() }],
        }
    }

    #[test]
    fn short_drafts_are_independent_and_keep_locked_media() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, id, root) = fixture(tmp.path());
        let orig = fs::read(root.join(PROJECT_FILE)).unwrap();
        let a = create(&app, &id, cut()).unwrap();
        let b = create(&app, &id, Cut { title: "另一段".into(), start: 40*SECOND, end: 70*SECOND, cues: vec![], ..cut() }).unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(b.duration, Some(30 * SECOND));
        assert_eq!(fs::read(root.join(PROJECT_FILE)).unwrap(), orig);
        let dir = Path::new(&a.dir);
        let p = Project::load(dir.join(PROJECT_FILE)).unwrap();
        let c = &p.tracks[0].clips[0];
        assert!(p.tracks[0].locked);
        assert_eq!((c.start, c.src_in, c.src_out), (0, 11 * SECOND, 26 * SECOND));
        assert_eq!(c.source.path().unwrap(), dir.join("shot.mp4").to_str().unwrap());
        assert_eq!(p.tracks[1].clips[0].start, SECOND);
        assert_eq!(p.tracks[2].kind, TrackKind::Text);
        assert!(p.cover.unwrap().at.is_some());
        for name in ["shot.mp4", "matte.mp4", ".yunxin/faces/points.json"] {
            assert_eq!(fs::read(dir.join(name)).unwrap(), b"data");
        }
        assert!(!dir.join("unused.mp4").exists() && !dir.join("chat.json").exists());
        assert!(!app.sessions.snapshot(&a.id).unwrap().can_undo);
    }

    #[test]
    fn invalid_or_changed_sources_never_publish_partial_drafts() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, id, root) = fixture(tmp.path());
        for bad in [Cut { revision: 1, ..cut() }, Cut { end: 122 * SECOND, ..cut() }, Cut { start: 14 * SECOND, ..cut() }] {
            assert!(create(&app, &id, bad).is_err());
        }
        let checks = std::cell::Cell::new(0);
        let result = save_copy_checked(&app, &id, &app.sessions.project(&id).unwrap(), || {
            checks.set(checks.get() + 1);
            if checks.get() == 5 { Err(CmdError::new("cancelled", "已停止")) } else { Ok(()) }
        });
        assert_eq!(result.unwrap_err().code, "cancelled");
        fs::remove_file(root.join("matte.mp4")).unwrap();
        assert!(create(&app, &id, cut()).is_err());
        #[cfg(unix)]
        {
            let other = tmp.path().join("other.mp4");
            fs::write(&other, b"private").unwrap();
            std::os::unix::fs::symlink(other, root.join("matte.mp4")).unwrap();
            assert!(create(&app, &id, cut()).is_err());
        }
        assert_eq!(fs::read_dir(app.store.root()).unwrap().count(), 1);
    }

    #[test]
    fn cleared_computed_caches_do_not_block_highlights_or_platform_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, id, root) = fixture(tmp.path());
        fs::create_dir_all(root.join(".yunxin/matte")).unwrap();
        fs::write(root.join(".yunxin/matte/shot.webm"), b"matte").unwrap();
        let mut p = Project::load(root.join(PROJECT_FILE)).unwrap();
        p.tracks[0].clips[0].matte = vec![core::MattePart {
            from: 0,
            to: 121 * SECOND,
            file: ".yunxin/matte/shot.webm".into(),
        }];
        p.save(root.join(PROJECT_FILE)).unwrap();

        fs::remove_dir_all(root.join(".yunxin/matte")).unwrap();
        fs::remove_dir_all(root.join(yunxin_core::faces::FACES_DIR)).unwrap();

        let short = create(&app, &id, cut()).unwrap();
        assert!(Path::new(&short.dir).join("shot.mp4").is_file());
        assert!(!Path::new(&short.dir).join(".yunxin/matte/shot.webm").exists());

        let adapted = crate::platforms::version(&app, &id, "bili", "center", 60, false, "cache-cleared", None).unwrap();
        let adapted_dir = adapted["draft"]["dir"].as_str().unwrap();
        assert!(Path::new(adapted_dir).join("shot.mp4").is_file());
    }

    #[test]
    fn existing_bilingual_captions_are_trimmed_with_the_picture() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, id, root) = fixture(tmp.path());
        let p = Project::load(root.join(PROJECT_FILE)).unwrap();
        let mut p = core::apply(&p, &[
            Op::AddTrack { kind: TrackKind::Caption, at: None, name: "双语".into(), id: Some("subs".into()) },
            Op::SetCues { track: "subs".into(), cues: vec![
                CueInput { start: 0, end: 4 * SECOND, text: "片头".into(), ..Default::default() },
                CueInput { start: 9 * SECOND, end: 12 * SECOND, text: "字幕".into(), second: Some("Caption".into()), ..Default::default() },
                CueInput { start: 24 * SECOND, end: 130 * SECOND, text: "末句".into(), ..Default::default() },
            ] },
        ]).unwrap().project;
        p.tracks[1].locked = true;
        p.save(root.join(PROJECT_FILE)).unwrap();
        let draft = create(&app, &id, Cut { cues: vec![], ..cut() }).unwrap();
        let q = app.sessions.snapshot(&draft.id).unwrap().project;
        let with_old_cues = excerpt(p.clone(), cut()).unwrap();
        assert_eq!(with_old_cues, excerpt(p.clone(), Cut { cues: vec![], ..cut() }).unwrap());
        assert_eq!(with_old_cues.tracks[1], q.tracks[1]);
        assert_eq!(with_old_cues.tracks.iter().filter(|t| t.kind == TrackKind::Caption).count(), 1);
        assert!(excerpt(p.clone(), Cut { start: 14 * SECOND, ..cut() }).is_err());
        for mode in ["hidden", "disabled", "outside"] {
            let mut input = p.clone();
            let captions = &mut input.tracks[1];
            match mode {
                "hidden" => captions.hidden = true,
                "disabled" => captions.clips.iter_mut().for_each(|c| c.disabled = true),
                _ => captions.clips.truncate(1),
            }
            let short = excerpt(input, cut()).unwrap();
            let visible: Vec<_> = short.tracks.iter().filter(|t| t.kind == TrackKind::Caption && !t.hidden)
                .flat_map(|t| &t.clips).filter(|c| !c.disabled).collect();
            assert_eq!(visible.len(), 1, "{mode}");
            assert!(matches!(&visible[0].source, Source::Cue(cue) if cue.text == "第一句"), "{mode}");
        }
        let subs = &q.tracks[1];
        assert!(subs.locked);
        assert_eq!(subs.clips.len(), 2);
        assert_eq!((subs.clips[0].start, subs.clips[0].end(), subs.clips[1].end()), (0, 2 * SECOND, 15 * SECOND));
        assert!(matches!(&subs.clips[0].source, Source::Cue(c) if c.second.as_deref() == Some("Caption")));
        assert_eq!(app.sessions.snapshot(&id).unwrap().project, p);
        let mut audio = Track::new("bed".into(), TrackKind::Audio);
        audio.clips.push(Clip::new("song".into(), Source::Audio {
            path: "song.mp3".into(), duration: None, stream: None
        }, 0, 0, 135 * SECOND));
        p.tracks.push(audio);
        assert!(excerpt(p.clone(), Cut {start: 105 * SECOND, end: 130 * SECOND, cues: vec![], ..cut()}).is_err());
        let tail = excerpt(p, Cut {start: 105 * SECOND, end: 120 * SECOND, cues: vec![], ..cut()}).unwrap();
        assert_eq!(core::duration(&tail), 15 * SECOND);
        assert_eq!(tail.tracks[1].clips[0].end(), 15 * SECOND);
    }

    #[test]
    fn transcription_input_is_the_audible_timeline_only() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Session::blank(tmp.path(), "旁白", Default::default());
        let Ok(tools) = s.tools() else { return };
        let r = core::Reporter::silent();
        let path = tmp.path().join("original.mp4");
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v","error","-nostdin","-f","lavfi","-i","color=s=128x72:r=8:d=4",
                "-f","lavfi","-i","sine=frequency=440:duration=4","-pix_fmt","yuv420p"])
            .arg(&path).status().unwrap().success());
        let src = Source::Video { path: "original.mp4".into(), duration: Some(4*SECOND) };
        s.editor.project.tracks[0].clips.push(Clip::new("original".into(), src, 0, 0, 4*SECOND));
        let voice: Vec<_> = (0..96_000).map(|n| (n as f32 * std::f32::consts::TAU * 880.0 / 48_000.0).sin() * 0.5).collect();
        fs::write(tmp.path().join("voice.wav"),crate::record::wav(&voice,48_000)).unwrap();
        let mut dub = Track::new("voice".into(),TrackKind::Audio);
        let audio = Source::Audio { path: "voice.wav".into(), duration: Some(2*SECOND), stream: None };
        dub.clips.push(Clip::new("dub".into(), audio, SECOND, 0, 2*SECOND));
        dub.solo = true;
        s.editor.project.tracks.push(dub);
        let wav = tmp.path().join("solo.wav");
        assert!(mix(&s,4*SECOND,&wav,&r).unwrap());
        let solo = fs::read(&wav).unwrap();
        let signal: Vec<_> = solo[44..].chunks_exact(2).map(|x| i16::from_le_bytes([x[0],x[1]])).collect();
        assert!(signal[..48_000].iter().chain(&signal[144_000..]).all(|v| *v == 0));
        let cycles = signal[60_000..72_000].windows(2).filter(|w| w[0] <= 0 && w[1] > 0).count();
        assert!((219..=221).contains(&cycles));
        s.editor.project.tracks[1].solo = false;
        s.editor.project.tracks[0].clips[0].audio.muted = true;
        let muted = tmp.path().join("muted.wav");
        assert!(mix(&s,4*SECOND,&muted,&r).unwrap());
        assert_eq!(fs::read(muted).unwrap(), solo);
        s.editor.project.tracks[1].clips[0].disabled = true;
        assert_eq!(listen(&mut s, false, &r).unwrap().data["state"], "silent");
        s.editor.project.tracks[0].clips[0].audio.muted = false;
        s.editor.project.tracks[0].muted = true;
        assert_eq!(listen(&mut s, false, &r).unwrap().data["state"], "silent");
        s.editor.project.tracks[0].muted = false;
        s.editor.project.tracks[0].clips[0].audio.volume = 0.0;
        assert_eq!(listen(&mut s, false, &r).unwrap().data["state"], "silent");
        s.editor.project.tracks[0].clips[0].audio.volume = 1.0;
        let picture = tmp.path().join("silent.mp4");
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v","error","-nostdin","-i"]).arg(&path)
            .args(["-an","-c:v","copy"]).arg(picture).status().unwrap().success());
        s.editor.project.tracks[0].clips[0].source = Source::Video { path: "silent.mp4".into(), duration: Some(4*SECOND) };
        assert_eq!(listen(&mut s, false, &r).unwrap().data["state"], "silent");
        r.cancel();
        assert_eq!(listen(&mut s, false, &r).unwrap_err().code, "cancelled");
    }

    #[test]
    fn local_music_and_cover_work_on_an_editable_short() {
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let library = tmp.path().join("Resources/library");
        fs::create_dir_all(&library).unwrap();
        fs::write(library.join("index.json"), br#"{"music":[],"sfx":[]}"#).unwrap();
        let (app, id, root) = fixture(tmp.path());
        app.sessions.set_brain(Box::new(|| None));
        let Ok(tools) = app.media.tools() else {
            eprintln!("没有 ffmpeg，跳过合成素材测试");
            return;
        };
        let video = root.join("test.mp4");
        let tone = tmp.path().join("music.wav");
        assert!(std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=15:d=18",
                "-f", "lavfi", "-i", "sine=frequency=440:duration=18", "-pix_fmt", "yuv420p"])
            .arg(&video).args(["-map", "1:a", "-t", "15"]).arg(&tone).status().unwrap().success());
        let mut p = Project::new(320, 180, core::Fps::new(15, 1));
        p.tracks[0].clips.push(Clip::new("video".into(), Source::Video {
            path: "test.mp4".into(), duration: Some(18 * SECOND)
        }, 0, 0, 18 * SECOND));
        p.save(root.join(PROJECT_FILE)).unwrap();
        app.media.save(&id, &[app.media.probe(&video).unwrap()]).unwrap();
        let listen = "highlight_listen";
        assert!(app.run_feature(&id, listen, &json!({})).is_err());
        assert_eq!(app.run_feature(&id, listen, &json!({"revision":1})).unwrap_err().code, "stale");
        assert_eq!(app.run_feature(&id, listen, &json!({"revision":0})).unwrap()["data"]["state"], "missing");
        assert!(app.running_job(&id).is_none());
        assert_eq!(app.sessions.snapshot(&id).unwrap().revision, 0);
        let draft = create(&app, &id, Cut { start: SECOND, end: 16 * SECOND, ..cut() }).unwrap();
        let dir = Path::new(&draft.dir);
        assert_eq!(app.media.list(&draft.id).unwrap()[0].path, dir.join("test.mp4").display().to_string());
        let before = app.sessions.snapshot(&draft.id).unwrap();
        let empty = app.run_feature(&draft.id, "yunxin.auto-music", &json!({"kind":"koubo"})).unwrap();
        assert_eq!(empty["data"]["clips"], json!([]));
        let after = app.sessions.snapshot(&draft.id).unwrap();
        assert_eq!((after.project, after.revision), (before.project, before.revision));
        let (items, skipped) = app.media.import_with(&draft.id, &[tone.display().to_string()], true).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.duration, Some(15 * SECOND));
        let source = Source::Audio { path: item.path.clone(), duration: item.duration, stream: None };
        let added = app.sessions.apply(&draft.id, &[
            Op::AddTrack { kind: TrackKind::Audio, at: None, name: "配乐".into(), id: Some("bed".into()) },
            Op::AddClip { track: "bed".into(), clip: Clip::new("tone".into(), source, 0, 0, 15 * SECOND) },
        ], crate::editor::By::Ui).unwrap();
        let reply = app.run_feature(&draft.id, "yunxin.auto-music", &json!({"kind":"koubo"})).unwrap();
        assert_eq!(reply["data"]["clips"], json!(["tone"]));
        let short = app.sessions.snapshot(&draft.id).unwrap().project;
        assert_eq!(short, added.project);
        assert_eq!(core::duration(&short), 15 * SECOND);
        let music = short.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap();
        let path = dir.join(music.clips[0].source.path().unwrap());
        assert!(path.starts_with(dir.join("assets")) && app.media.probe(&path).unwrap().has_audio);
        let captions = short.tracks.iter().find(|t| t.kind == TrackKind::Caption).unwrap();
        assert_eq!(captions.clips[0].start, 10 * SECOND);
        assert!(!captions.locked);
        if yunxin_render::Gpu::new().is_err() {
            eprintln!("导入配乐已验证，当前环境无可用显卡，跳过封面渲染");
            return;
        }
        let at = short.cover.unwrap().at.unwrap();
        let input = json!({"cover":{"designs":[{"width":320,"height":180,"background":{"type":"frame","at":at},"layers":[]}]}});
        let saved = app.run_feature(&draft.id, "yunxin.cover-save", &input).unwrap();
        let output = Path::new(saved["data"]["image"].as_str().unwrap());
        let info = app.media.probe(output).unwrap();
        assert_eq!((info.width, info.height), (Some(320), Some(180)));
        assert_eq!(app.store.info(&draft.id).unwrap().cover.unwrap(), output.display().to_string());
        assert_eq!(Project::load(root.join(PROJECT_FILE)).unwrap(), p);
        eprintln!("离线拆条、字幕、导入配乐、封面渲染通过");
    }
}

#[cfg(test)]
mod props_shell_data {
    use super::*;
    use std::sync::Arc;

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
        fn chance(&mut self, percent: u64) -> bool {
            self.below(100) < percent
        }
    }

    #[test]
    fn cleared_caches_never_block_copies_and_lost_media_always_does() {
        let seed = 103;
        let mut r = Rng::new(seed);
        for case in 0..120 {
            let tmp = tempfile::tempdir().unwrap();
            let dirs = crate::dirs::Dirs::new(tmp.path().join("data"), tmp.path().join("cache"), &tmp.path().join("movies"));
            let app = App::new(dirs, tmp.path().join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap();
            let id = app.store.create(Some("原片"), crate::new_project).unwrap().id;
            let root = app.store.dir(&id).unwrap();
            let mut p = Project::load(root.join(PROJECT_FILE)).unwrap();
            let k = 1 + r.below(4) as usize;
            let mut caches = Vec::new();
            for i in 0..k {
                let shot = format!("shot{i}.mp4");
                std::fs::write(root.join(&shot), format!("shot{i}")).unwrap();
                let (matte, face) = (format!(".yunxin/matte/m{i}.webm"), format!("{}/f{i}.json", yunxin_core::faces::FACES_DIR));
                for f in [&matte, &face] {
                    std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
                    std::fs::write(root.join(f), b"computed").unwrap();
                }
                let path = if r.chance(50) { shot.clone() } else { root.join(&shot).display().to_string() };
                let with_matte = r.chance(70);
                let with_face = r.chance(70);
                if with_matte { caches.push(matte.clone()); }
                if with_face { caches.push(face.clone()); }
                p.tracks[0].clips.push(Clip {
                    id: format!("c{i}").as_str().into(), start: i as Us * 10 * SECOND, src_in: 0, src_out: 10 * SECOND,
                    source: Source::Video { path, duration: None },
                    face_points: with_face.then(|| face.clone()),
                    matte: if with_matte { vec![core::MattePart { from: 0, to: 10 * SECOND, file: matte.clone() }] } else { vec![] },
                    ..Default::default()
                });
            }
            let how = r.below(4);
            match how {
                0 => { let _ = std::fs::remove_dir_all(root.join(".yunxin/matte")); }
                1 => { let _ = std::fs::remove_dir_all(root.join(yunxin_core::faces::FACES_DIR)); }
                2 => { let _ = std::fs::remove_dir_all(root.join(".yunxin")); }
                _ => {
                    for c in &caches {
                        if r.chance(50) { let _ = std::fs::remove_file(root.join(c)); }
                    }
                }
            }
            let lost = r.chance(20).then(|| format!("shot{}.mp4", r.below(k as u64)));
            if let Some(f) = &lost {
                std::fs::remove_file(root.join(f)).unwrap();
            }
            let input = format!("种子 {seed} 第 {case} 组：{k} 段、算好的 {caches:?}、清法 {how}、丢了 {lost:?}");
            let drafts_before = std::fs::read_dir(app.store.root()).unwrap().count();
            let got = save_copy_checked(&app, &id, &p, || Ok(()));
            match lost {
                Some(_) => {
                    let e = got.expect_err(&input);
                    assert_eq!(e.code, "not_found", "{input}：{e:?}");
                    assert_eq!(std::fs::read_dir(app.store.root()).unwrap().count(), drafts_before, "{input}：留了半截草稿");
                }
                None => {
                    let info = got.unwrap_or_else(|e| panic!("{input}：{e:?}"));
                    let dir = Path::new(&info.dir);
                    let q = Project::load(dir.join(PROJECT_FILE)).unwrap();
                    for c in &q.tracks[0].clips {
                        let src = dir.join(c.source.path().unwrap());
                        assert!(src.is_file() && src.starts_with(dir), "{input}：副本里的 {} 不在副本文件夹里", src.display());
                    }
                    for f in &caches {
                        assert_eq!(dir.join(f).is_file(), root.join(f).is_file(), "{input}：{f} 拷没拷不对");
                    }
                }
            }
        }
    }
}
