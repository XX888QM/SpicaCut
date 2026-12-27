use crate::{
    editor::By,
    error::{CmdError, Res},
    App,
};
use serde_json::{json, Value};
use std::{
    io::{Seek, Write},
    path::Path,
    sync::Arc,
};
use yunxin_core::{query, Clip, Id, Op, Project, Prop, Reporter, Source};
use yunxin_engine::voice::{apply, Voice};

const RATE: usize = 24_000;
const MAX: usize = 290 * RATE;

pub(crate) struct Preview {
    draft: String,
    clip: Clip,
    file: tempfile::NamedTempFile,
}

fn err(message: &str) -> CmdError {
    CmdError::new("voice_change", message)
}

fn offline(key: &str) -> Res<()> {
    if key != "@offline" {
        return Err(err("只支持在本机换音色，请重新选择音色"));
    }
    Ok(())
}

pub(crate) async fn voices(_: &App, key: String) -> Res<Value> {
    offline(&key)?;
    Ok(Value::Array(
        Voice::ALL
            .into_iter()
            .map(|v| json!({"id": v.id(), "name": v.name(), "description": ""}))
            .collect(),
    ))
}

fn check<'a>(p: &'a Project, expected: &Clip) -> Res<&'a Clip> {
    let stale = || err("片段已变动，请重新选择后再换音色");
    let (track, c) = query::find_clip(p, &expected.id).ok_or_else(stale)?;
    if c != expected {
        return Err(stale());
    }
    if !query::track_audible(p, track) || c.audio.muted || c.audio.volume <= 0.0 {
        return Err(err("片段或所在轨道已静音，请先恢复声音"));
    }
    if track.locked
        || c.disabled
        || c.reverse
        || c.src_in < 0
        || !(300_000..=1_200_000_000).contains(&c.src_len())
    {
        return Err(err("请选择未锁定、正放且长 0.3 秒至 20 分钟的片段"));
    }
    match c.source {
        Source::Audio { .. } | Source::Video { .. } => Ok(c),
        _ => Err(err("请选择音频或保留原声的视频")),
    }
}

fn extract(ffmpeg: &Path, draft: &Path, c: &Clip) -> Res<Vec<u8>> {
    let (path, stream) = match &c.source {
        Source::Audio { path, stream, .. } => (path, stream.unwrap_or(0)),
        Source::Video { path, .. } => (path, 0),
        _ => return Err(err("片段没有声音")),
    };
    let input = draft
        .join(path)
        .canonicalize()
        .map_err(|_| err("找不到原素材"))?;
    if !input.is_file()
        || (!Path::new(path).is_absolute() && !input.starts_with(draft.canonicalize()?))
    {
        return Err(err("无法读取这段素材"));
    }
    let output = std::process::Command::new(ffmpeg)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "mov,matroska,webm,wav,mp3,aac,avi,ogg,flac,aiff,caf,mpegts,asf,mpeg,amr",
        ])
        .args(["-ss", &format!("{:.6}", c.src_in as f64 / 1e6), "-i"])
        .arg(input)
        .args([
            "-t",
            &format!("{:.6}", c.src_len() as f64 / 1e6),
            "-map",
            &format!("0:a:{stream}"),
            "-vn",
            "-sn",
            "-dn",
            "-ac",
            "1",
            "-ar",
            &RATE.to_string(),
            "-f",
            "s16le",
            "pipe:1",
        ])
        .output()
        .map_err(|_| err("无法提取片段声音"))?;
    let expected = ((c.src_len() * RATE as i64 + 500_000) / 1_000_000) as usize;
    let mut pcm = output.stdout;
    if !output.status.success() || pcm.len() / 2 + RATE / 10 < expected {
        return Err(err("所选片段没有完整的音轨"));
    }
    pcm.resize(expected * 2, 0);
    Ok(pcm)
}

fn piece_samples(pcm: &[u8]) -> usize {
    if pcm.len() <= MAX * 2 {
        return pcm.len() / 2;
    }
    let start = MAX - 60 * RATE;
    let window = RATE / 10;
    let quiet = pcm[start * 2..MAX * 2]
        .chunks_exact(window * 2)
        .enumerate()
        .min_by_key(|(_, block)| {
            block
                .chunks_exact(2)
                .map(|b| i64::from(i16::from_le_bytes([b[0], b[1]])).pow(2))
                .sum::<i64>()
        })
        .map_or(0, |(i, _)| i);
    start + quiet * window + window / 2
}

fn change(voice: Voice, pcm: &[u8]) -> Res<Vec<u8>> {
    let samples: Vec<_> = pcm
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect();
    let changed = apply(voice, &samples, 1, RATE as u32, &Reporter::silent())?;
    if changed.len() != samples.len() || !changed.iter().all(|s| s.is_finite()) {
        return Err(err("换音色后的声音不完整"));
    }
    Ok(crate::record::wav(&changed, RATE as u32))
}

fn same_clip(app: &App, id: &str, clip: &Clip) -> Res<()> {
    if app.sessions.current().as_deref() != Some(id) {
        return Err(err("草稿已切换，请重新选择片段"));
    }
    check(&app.sessions.project(id)?, clip)?;
    Ok(())
}

pub(crate) async fn make(
    app: Arc<App>,
    id: String,
    clip: Value,
    voice: String,
    key: String,
    confirmed: bool,
) -> Res<String> {
    offline(&key)?;
    if !confirmed {
        return Err(err("请先确认有权使用这段声音"));
    }
    let voice = Voice::ALL
        .into_iter()
        .find(|v| v.id() == voice)
        .ok_or_else(|| err("请选择本机音色"))?;
    let mut slot = app
        .voice_preview
        .try_lock()
        .map_err(|_| err("正在换音色，请勿重复提交"))?;
    let clip: Clip = serde_json::from_value(clip).map_err(|_| err("片段数据不完整"))?;
    let draft = app.store.dir(&id)?;
    let (a, c, pid) = (app.clone(), clip.clone(), id.clone());
    let file = tauri::async_runtime::spawn_blocking(move || -> Res<_> {
        same_clip(&a, &pid, &c)?;
        let pcm = extract(&a.media.tools()?.ffmpeg, &draft, &c)?;
        let mut file = tempfile::Builder::new()
            .prefix("voice-")
            .suffix(".wav")
            .tempfile_in(a.dirs.cache.canonicalize()?)?;
        let mut header = crate::record::wav(&[], RATE as u32);
        let size = pcm.len() as u32;
        header[4..8].copy_from_slice(&(size + 36).to_le_bytes());
        header[40..44].copy_from_slice(&size.to_le_bytes());
        file.write_all(&header)?;
        let mut rest = pcm.as_slice();
        while !rest.is_empty() {
            same_clip(&a, &pid, &c)?;
            let n = piece_samples(rest) * 2;
            let part = change(voice, &rest[..n])?;
            file.write_all(&part[44..])?;
            rest = &rest[n..];
        }
        file.as_file().sync_all()?;
        Ok(file)
    })
    .await
    .map_err(|_| err("无法处理声音"))??;
    same_clip(&app, &id, &clip)?;
    let path = file.path().to_string_lossy().into_owned();
    *slot = Some(Preview {
        draft: id,
        clip,
        file,
    });
    Ok(path)
}

fn ops(c: &Clip, path: String, new_id: Id) -> Res<Vec<Op>> {
    let mut ops = Vec::new();
    let id = if matches!(c.source, Source::Video { .. }) {
        ops.push(Op::DetachAudio {
            clip: c.id.clone(),
            id: Some(new_id.clone()),
        });
        new_id
    } else {
        c.id.clone()
    };
    let source = Source::Audio {
        path,
        duration: Some(c.src_len()),
        stream: None,
    };
    ops.push(Op::ReplaceSource {
        clip: id.clone(),
        source,
    });
    if let Some(keys) = c.keyframes.get(&Prop::Volume).filter(|_| c.src_in != 0) {
        let mut keys = keys.clone();
        for k in &mut keys {
            k.at =
                k.at.checked_sub(c.src_in)
                    .ok_or_else(|| err("音量点时间超出范围"))?;
        }
        ops.push(Op::Set {
            clip: id,
            path: "/keyframes/volume".into(),
            value: serde_json::to_value(keys)?,
        });
    }
    Ok(ops)
}

pub(crate) fn finish(app: &App, id: &str, path: &str, apply: bool) -> Res<()> {
    let mut slot = app
        .voice_preview
        .try_lock()
        .map_err(|_| err("正在换音色"))?;
    let made = slot
        .as_mut()
        .filter(|m| m.draft == id && m.file.path() == Path::new(path))
        .ok_or_else(|| err("试听已失效"))?;
    if apply {
        if app.sessions.current().as_deref() != Some(id) {
            return Err(err("草稿已切换"));
        }
        app.sessions.with(id, By::Ui, |session| {
            let c = check(session.project(), &made.clip)?;
            let root = session.dir.canonicalize()?;
            let mut dir = root.clone();
            for part in ["assets", "换声"] {
                dir.push(part);
                std::fs::create_dir_all(&dir)?;
                if dir.canonicalize()? != dir {
                    return Err(err("换声文件夹指向了别处"));
                }
            }
            let mut saved = tempfile::Builder::new()
                .prefix("voice-")
                .suffix(".wav")
                .tempfile_in(&dir)?;
            made.file.rewind()?;
            std::io::copy(&mut made.file, &mut saved)?;
            saved.as_file().sync_all()?;
            let file = saved.path();
            let rel = file
                .strip_prefix(&root)
                .map_err(|_| err("无法保存换声结果"))?;
            let changes = ops(
                c,
                rel.to_string_lossy().into_owned(),
                Id(file
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()),
            )?;
            let result = session.apply(&changes, "换音色");
            if result.is_ok()
                || session.project().all_clips().iter().any(
                    |c| matches!(&c.source, Source::Audio { path, .. } if Path::new(path) == rel),
                )
            {
                saved.disable_cleanup(true);
            }
            result?;
            Ok(())
        })?;
    }
    *slot = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use yunxin_core::{Editor, Keyframe, Speed, Track, TrackKind};

    fn app(root: &Path) -> Arc<App> {
        let dirs =
            crate::dirs::Dirs::new(root.join("data"), root.join("cache"), &root.join("movies"));
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/UI/debug");
        Arc::new(App::new(dirs, tools, false, None, Arc::new(|_, _| {})).unwrap())
    }

    #[test]
    fn local_effect_preserves_duration_and_changes_the_signal() {
        let samples: Vec<_> = (0..RATE).map(|i| (i as f32 * 0.031).sin() * 0.4).collect();
        let original = crate::record::wav(&samples, RATE as u32);
        let changed = change(Voice::Phone, &original[44..]).unwrap();
        assert_eq!(changed.len(), original.len());
        assert_ne!(changed, original);
        assert!(changed[44..].iter().any(|&b| b != 0));
        let mut pcm = vec![1; (MAX + 1) * 2];
        pcm[(MAX - 2 * RATE) * 2..(MAX - RATE) * 2].fill(0);
        assert!((MAX - 2 * RATE..MAX - RATE).contains(&piece_samples(&pcm)));
    }

    #[tokio::test]
    async fn only_confirmed_local_voices_are_accepted() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let local = voices(&a, "@offline".into()).await.unwrap();
        assert_eq!(local.as_array().unwrap().len(), Voice::ALL.len());
        assert!(voices(&a, "old-value".into()).await.is_err());
        for (key, voice, confirmed, msg) in [
            ("old-value", "girl", true, "本机"),
            ("@offline", "../file", true, "音色"),
            ("@offline", "girl", false, "确认"),
        ] {
            let e = make(
                a.clone(),
                "id".into(),
                Value::Null,
                voice.into(),
                key.into(),
                confirmed,
            )
            .await
            .unwrap_err();
            assert!(e.message.contains(msg));
        }
        assert!(finish(&a, "id", "unused", true).is_err());
    }

    #[test]
    fn muted_streams_are_never_sent() {
        let c = Clip::new(
            Id("audio".into()),
            Source::Audio {
                path: "in.wav".into(),
                duration: None,
                stream: None,
            },
            0,
            0,
            500_000,
        );
        let mut track = Track::new(Id("t".into()), TrackKind::Audio);
        track.clips.push(c);
        let mut p = Project {
            tracks: vec![track],
            ..Default::default()
        };
        let allowed = |p: &Project| check(p, &p.tracks[0].clips[0]).is_ok();
        assert!(allowed(&p));
        p.tracks[0].muted = true;
        assert!(!allowed(&p));
        p.tracks[0].muted = false;
        p.tracks[0].clips[0].audio.muted = true;
        assert!(!allowed(&p));
        p.tracks[0].clips[0].audio.muted = false;
        p.tracks[0].clips[0].audio.volume = 0.0;
        assert!(!allowed(&p));
        p.tracks[0].clips[0].audio.volume = 1.0;
        p.tracks[0].clips[0].reverse = true;
        assert!(!allowed(&p));
    }

    #[test]
    fn video_keeps_cut_speed_volume_link_and_one_undo() {
        let mut c = Clip::new(
            Id("v".into()),
            Source::Video {
                path: "video.mov".into(),
                duration: None,
            },
            0,
            1_000_000,
            3_000_000,
        );
        c.speed = Speed::Constant(2.0);
        c.audio.volume = 0.8;
        c.audio.fade_in = 120_000;
        c.keyframes.insert(
            Prop::Volume,
            vec![
                Keyframe {
                    at: 1_000_000,
                    value: 1.0,
                    ease: Default::default(),
                },
                Keyframe {
                    at: 2_000_000,
                    value: 0.2,
                    ease: Default::default(),
                },
            ],
        );
        let mut track = Track::new(Id("video".into()), TrackKind::Video);
        track.clips.push(c.clone());
        let p = Project {
            tracks: vec![track],
            ..Default::default()
        };
        let mut editor = Editor::new(p.clone());
        let aid = Id("changed".into());
        editor
            .apply(&ops(&c, "voice.wav".into(), aid.clone()).unwrap(), "换音色")
            .unwrap();
        let video = query::find_clip(&editor.project, &c.id).unwrap().1;
        let audio = query::find_clip(&editor.project, &aid).unwrap().1;
        assert_eq!(video.audio.volume, 0.0);
        assert!(video.link.is_some() && video.link == audio.link);
        assert_eq!(
            (audio.start, audio.src_in, audio.src_out),
            (0, 0, 2_000_000)
        );
        assert_eq!(audio.speed, c.speed);
        for at in [10_000, 500_000, 800_000] {
            assert_eq!(query::volume_at(audio, at), query::volume_at(&c, at));
        }
        editor.undo().unwrap();
        assert_eq!(editor.project.tracks, p.tracks);
    }

    #[tokio::test]
    async fn isolated_preview_rejects_stale_edits_and_persists_only_on_use() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let id = a.store.create(Some("换声"), crate::new_project).unwrap().id;
        let draft = a.store.dir(&id).unwrap();
        a.sessions.open(&id).unwrap();
        let mut samples = vec![0.7; RATE * 2];
        samples[RATE / 2..RATE].fill(0.0);
        let original = crate::record::wav(&samples, RATE as u32);
        std::fs::write(draft.join("in.wav"), &original).unwrap();
        let input: Vec<Op> = serde_json::from_value(json!([
          {"op":"add_track","kind":"audio","id":"t9"},
          {"op":"add_clip","track":"t9","clip":{"id":"a","src_in":500000,"src_out":1000000,"start":200000,"source":{"type":"audio","path":"in.wav","stream":0}}}
        ])).unwrap();
        let p = a.sessions.apply(&id, &input, By::Ui).unwrap().project;
        let c = query::find_clip(&p, &Id("a".into())).unwrap().1;
        let pcm = extract(&a.media.tools().unwrap().ffmpeg, &draft, c).unwrap();
        assert_eq!(pcm.len(), RATE);
        assert!(pcm.iter().all(|&b| b == 0));
        let start = || {
            make(
                a.clone(),
                id.clone(),
                json!(c),
                "phone".into(),
                "@offline".into(),
                true,
            )
        };
        let preview = start().await.unwrap();
        assert_eq!(std::fs::metadata(&preview).unwrap().len(), 44 + RATE as u64);
        assert!(Path::new(&preview).starts_with(a.dirs.cache.canonicalize().unwrap()));
        assert!(!draft.join("assets/换声").exists());
        assert_eq!(a.sessions.project(&id).unwrap(), p);
        assert!(finish(&a, &id, "other", true).is_err());
        let change: Vec<Op> =
            serde_json::from_value(json!([{"op":"set","clip":"a","path":"/name","value":"改名"}]))
                .unwrap();
        a.sessions.apply(&id, &change, By::Ui).unwrap();
        assert!(finish(&a, &id, &preview, true).is_err());
        finish(&a, &id, &preview, false).unwrap();
        assert!(!Path::new(&preview).exists());
        assert!(start().await.is_err());
        a.sessions.undo(&id, By::Undo).unwrap();
        let preview = start().await.unwrap();
        finish(&a, &id, &preview, true).unwrap();
        assert!(finish(&a, &id, &preview, true).is_err());
        a.sessions.close(&id);
        let reopened = a.sessions.open(&id).unwrap().project;
        let audio = query::find_clip(&reopened, &c.id).unwrap().1;
        let Source::Audio {
            path, stream: None, ..
        } = &audio.source
        else {
            panic!("未替换为独立音频")
        };
        assert!(path.starts_with("assets/换声/"));
        assert!(!Path::new(&preview).exists());
        assert_eq!(
            (audio.start, audio.src_in, audio.src_out),
            (200000, 0, 500000)
        );
        assert_eq!(
            a.sessions.undo(&id, By::Undo).unwrap().project.tracks,
            p.tracks
        );
        assert_eq!(std::fs::read(draft.join("in.wav")).unwrap(), original);
        assert!(draft.join(path).is_file());
    }
}
