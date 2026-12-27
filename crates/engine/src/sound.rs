
use crate::session::{io_err, oops, write_atomic, Reply, Session};
use serde_json::{json, Value};
use yunxin_audio::voice::Voice;
use serde::{Deserialize, Serialize};
use yunxin_core::{fmt_time, query, to_secs, Clip, Ease, Error, Id, Keyframe, Op, Project, Prop, Result, Source, Speed, Track, TrackKind, Us};

pub const TRY_LEN: Us = 4_000_000;
pub const TRY_DIR: &str = ".yunxin/try";

pub const DUCK_SPEAK: f64 = -17.0;
pub const DUCK_BETWEEN: f64 = -10.0;
const DUCK: &str = "duck";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Line {
    volume: f64,
    keys: Vec<Keyframe>,
    fade_in: Us,
    fade_out: Us,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct DuckRec {
    clip: Id,
    src: String,
    was: Line,
    made: Line,
}

fn line_of(c: &Clip) -> Line {
    Line { volume: c.audio.volume, keys: c.keyframes.get(&Prop::Volume).cloned().unwrap_or_default(), fade_in: c.audio.fade_in, fade_out: c.audio.fade_out }
}

fn set_line(id: &Id, l: &Line) -> [Op; 4] {
    let set = |path: &str, value: serde_json::Value| Op::Set { clip: id.clone(), path: path.into(), value };
    [set("/audio/volume", json!(l.volume)), set("/keyframes/volume", json!(l.keys)), set("/audio/fade_in", json!(l.fade_in)), set("/audio/fade_out", json!(l.fade_out))]
}

fn duck_recs(p: &Project) -> Vec<DuckRec> {
    serde_json::from_value(crate::beat::meta(p, DUCK)["recs"].clone()).unwrap_or_default()
}

fn rec_of<'a>(recs: &'a [DuckRec], c: &Clip) -> Result<Option<&'a DuckRec>> {
    if let Some(r) = recs.iter().find(|r| r.clip == c.id) {
        return Ok(Some(r));
    }
    let keys = c.keyframes.get(&Prop::Volume).map_or(&[][..], Vec::as_slice);
    let mut matches = recs.iter().filter(|r| Some(r.src.as_str()) == c.source.path() && r.made.keys == keys && r.made.volume == c.audio.volume);
    let Some(first) = matches.next() else { return Ok(None) };
    if matches.any(|r| r.was != first.was || r.made != first.made) {
        return Err(oops(format!("配乐「{}」有多条不同的音量记录，无法确定原音量，请手动调整", query::display_name(c))));
    }
    Ok(Some(first))
}

fn live(recs: &[DuckRec], p: &Project, done: &[Id]) -> Result<Vec<DuckRec>> {
    let mut kept = Vec::new();
    for c in p.all_clips().into_iter().filter(|c| !done.contains(&c.id)) {
        if let Some(r) = rec_of(recs, c)? {
            kept.push(DuckRec { clip: c.id.clone(), ..r.clone() });
        }
    }
    Ok(kept)
}

pub(crate) fn amount(input: &Value) -> Result<u8> {
    let a = input.get("amount").and_then(Value::as_f64).unwrap_or(1.0);
    if !(0.01..=1.0).contains(&a) {
        return Err(oops("amount 是力度，0.01–1（界面上 1%–100%）"));
    }
    Ok((a * 100.0).round() as u8)
}

fn is_enhance(v: Option<&str>) -> bool {
    matches!(v.and_then(Voice::from_id), Some(Voice::Enhance(_)))
}

fn wav16(x: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let data = (x.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 2);
    for part in [&b"RIFF"[..], &(36 + data).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &channels.to_le_bytes(), &rate.to_le_bytes(), &(rate * channels as u32 * 2).to_le_bytes(), &(channels * 2).to_le_bytes(), &16u16.to_le_bytes(), b"data", &data.to_le_bytes()] {
        b.extend_from_slice(part);
    }
    for v in x {
        b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    b
}

impl Session {
    pub fn duck_with(&mut self, clips: &[Id], speak_db: f64, between_db: f64) -> Result<Reply> {
        if !(-60.0..=0.0).contains(&speak_db) || !(-60.0..=0.0).contains(&between_db) {
            return Err(oops("speak、between 是音量（dB），−60 到 0"));
        }
        if speak_db > between_db {
            return Err(oops("说话时的音量要比句间小（数字更负）"));
        }
        let beds;
        let clips = if clips.is_empty() {
            beds = self.music_beds();
            if beds.is_empty() {
                return Err(oops("片子里没找到配乐，先选一段音乐"));
            }
            &beds[..]
        } else {
            clips
        };
        let runs = self.speech_runs(clips)?;
        let duck = yunxin_audio::duck::Duck { speak_db, between_db, ..Default::default() };
        let p = self.project();
        let previous = duck_recs(p);
        let mut recs = live(&previous, p, clips)?;
        let (mut ops, mut fades) = (Vec::new(), Vec::new());
        for id in clips {
            let c = query::find_clip(p, id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))?.1;
            let mut was = line_of(c);
            if let Some(old) = rec_of(&previous, c)? {
                if (was.volume, &was.keys) == (old.made.volume, &old.made.keys) {
                    was.volume = old.was.volume;
                    was.keys.clone_from(&old.was.keys);
                }
                if (was.fade_in, was.fade_out) == (old.made.fade_in, old.made.fade_out) {
                    (was.fade_in, was.fade_out) = (old.was.fade_in, old.was.fade_out);
                }
            }
            let keys: Vec<Keyframe> = duck.keys(&runs, c.start, c.end()).iter().map(|k| Keyframe { at: c.moment_at(c.start + k.t), value: k.gain as f64, ease: Ease::Linear }).collect();
            let (fade_in, fade_out) = if (was.fade_in, was.fade_out) == (0, 0) {
                fades.push(query::display_name(c));
                ((c.len() / 4).min(1_500_000), (c.len() / 4).min(2_500_000))
            } else {
                (was.fade_in, was.fade_out)
            };
            recs.retain(|r| r.clip != c.id);
            recs.push(DuckRec { clip: c.id.clone(), src: c.source.path().unwrap_or("").into(), was, made: Line { volume: 1.0, keys, fade_in, fade_out } });
            ops.extend(set_line(id, &recs.last().expect("刚放进去").made));
        }
        let after = yunxin_core::apply(p, &ops)?.project;
        for r in recs.iter_mut().filter(|r| clips.contains(&r.clip)) {
            if let Some((_, c)) = query::find_clip(&after, &r.clip) {
                r.made = line_of(c);
            }
        }
        ops.push(crate::beat::set_meta(DUCK, &json!({ "recs": recs })));
        self.apply(&ops, "配乐自动变小")?;
        let mut lines = vec![if runs.is_empty() { "没找到说话的地方，配乐保持小声".to_string() } else { format!("说话时配乐自动变小了（说话时 {speak_db} dB、句间 {between_db} dB）") }];
        if !fades.is_empty() {
            lines.push(format!("{} 加了淡入淡出（开头最多 1.5 秒、结尾最多 2.5 秒）", fades.join("、")));
        }
        Ok(Reply::new(lines, json!({ "speech": runs.len(), "clips": clips, "speak": speak_db, "between": between_db })))
    }

    pub fn duck_off(&mut self, clips: &[Id]) -> Result<Reply> {
        let p = self.project();
        let recs = duck_recs(p);
        let all: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        let targets: Vec<&Clip> = if clips.is_empty() {
            all
        } else {
            clips.iter().map(|id| all.iter().copied().find(|c| &c.id == id).ok_or_else(|| Error::not_found(format!("找不到片段 {id}")))).collect::<Result<_>>()?
        };
        let (mut ops, mut done, mut touched, mut never, mut restored) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for c in targets {
            let Some(r) = rec_of(&recs, c)? else {
                if !clips.is_empty() {
                    never.push(query::display_name(c));
                }
                continue;
            };
            let now = line_of(c);
            if (now.volume, &now.keys) != (r.made.volume, &r.made.keys) {
                touched.push(query::display_name(c));
                continue;
            }
            let same_fades = (now.fade_in, now.fade_out) == (r.made.fade_in, r.made.fade_out);
            let back = Line { fade_in: if same_fades { r.was.fade_in } else { now.fade_in }, fade_out: if same_fades { r.was.fade_out } else { now.fade_out }, ..r.was.clone() };
            ops.extend(set_line(&c.id, &back));
            restored.push(c.id.clone());
            done.push(query::display_name(c));
        }
        if done.is_empty() && touched.is_empty() {
            return Err(oops(if clips.is_empty() { "没有找到用过“配乐自动变小”的片段".to_string() } else { format!("这几段没用过“配乐自动变小”：{}", never.join("、")) }));
        }
        if !ops.is_empty() {
            ops.push(crate::beat::set_meta(DUCK, &json!({ "recs": live(&recs, p, &restored)? })));
            self.apply(&ops, "去掉配乐自动变小")?;
        }
        let mut lines = Vec::new();
        if !done.is_empty() {
            lines.push(format!("{} 段配乐不再自动变小，原来的音量线还原了", done.len()));
        }
        if !touched.is_empty() {
            lines.push(format!("{} 的音量线变小以后又改过，没动（要去掉自己改，或者撤销）", touched.join("、")));
        }
        if !never.is_empty() {
            lines.push(format!("{} 没用过配乐自动变小", never.join("、")));
        }
        Ok(Reply::new(lines, json!({ "clips": done, "touched": touched })))
    }

    pub fn voice_enhance(&mut self, clips: &[Id], amount: u8, off: bool) -> Result<Reply> {
        let p = self.project();
        let beds = if clips.is_empty() { self.music_beds() } else { vec![] };
        let picked: Vec<(&Clip, bool)> = p
            .tracks
            .iter()
            .filter(|t| matches!(t.kind, TrackKind::Video | TrackKind::Audio))
            .flat_map(|t| t.clips.iter().map(move |c| (c, t.locked)))
            .filter(|(c, _)| if clips.is_empty() { matches!(c.source, Source::Video { .. } | Source::Audio { .. }) && !c.audio.muted && c.audio.volume > 0.0 && !beds.contains(&c.id) } else { clips.contains(&c.id) })
            .collect();
        if let Some(lost) = clips.iter().find(|id| !picked.iter().any(|(c, _)| &c.id == *id)) {
            return Err(Error::not_found(format!("找不到片段 {lost}")));
        }
        let key = Voice::Enhance(amount.clamp(1, 100)).key();
        let (mut ops, mut replaced, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
        for (c, locked) in picked {
            let name = query::display_name(c);
            if !matches!(c.source, Source::Video { .. } | Source::Audio { .. }) {
                return Err(oops(format!("「{name}」没有声音")));
            }
            let now = c.audio.voice.as_deref();
            if off && !is_enhance(now) || !off && now == Some(key.as_str()) {
                continue;
            }
            if locked {
                skipped.push(format!("{name}（轨道锁着）"));
                continue;
            }
            if let Some(v) = now.and_then(Voice::from_id).filter(|v| !matches!(v, Voice::Enhance(_))) {
                replaced.push(format!("{name}（{}）", v.name()));
            }
            ops.push(Op::Set { clip: c.id.clone(), path: "/audio/voice".into(), value: if off { Value::Null } else { json!(key) } });
        }
        let changed: Vec<Id> = ops.iter().filter_map(|o| if let Op::Set { clip, .. } = o { Some(clip.clone()) } else { None }).collect();
        if !ops.is_empty() {
            let notes: Vec<String> = ops.iter().map(|_| if off { "去掉人声增强".into() } else { format!("人声增强 {amount}%") }).collect();
            self.apply_noted(&ops, &notes, if off { "去掉人声增强" } else { "人声增强" })?;
        }
        let mut lines = vec![match (off, ops.len()) {
            (true, 0) => "没有加过人声增强的片段".to_string(),
            (false, 0) if skipped.is_empty() => format!("这几段已经是人声增强 {amount}% 了"),
            (false, 0) => "一段都没改".to_string(),
            (true, n) => format!("{n} 段去掉了人声增强"),
            (false, n) => format!("{n} 段加上了人声增强（力度 {amount}%）：说话更清楚、齿音不刺，响度不变。预览混好就能听到，导出也一样"),
        }];
        if !replaced.is_empty() {
            lines.push(format!("人声增强和变声只能选一个，换掉了原来的变声：{}", replaced.join("、")));
        }
        if !skipped.is_empty() {
            lines.push(format!("跳过了：{}", skipped.join("、")));
        }
        Ok(Reply::new(lines, json!({ "clips": changed, "amount": amount as f64 / 100.0, "replaced": replaced, "skipped": skipped })))
    }

    pub fn voice_try(&self, clip: &Id, mode: &str, amount: u8, at: Option<Us>) -> Result<Reply> {
        let t0 = std::time::Instant::now();
        let c = query::find_clip(self.project(), clip).ok_or_else(|| Error::not_found(format!("找不到片段 {clip}")))?.1;
        if !matches!(c.source, Source::Video { .. } | Source::Audio { .. }) {
            return Err(oops(format!("「{}」没有声音", query::display_name(c))));
        }
        if c.audio.volume <= 0.0 {
            return Err(oops("这段的声音关着（音量是 0），试听不了；分离过音频的，去试听分出来的那段"));
        }
        let mut audio = c.audio.clone();
        let what = match mode {
            "off" => {
                (audio.denoise, audio.voice) = (false, None);
                "原声".to_string()
            }
            "denoise" => {
                audio.denoise = true;
                "降噪".to_string()
            }
            "enhance" => {
                audio.voice = Some(Voice::Enhance(amount.clamp(1, 100)).key());
                format!("人声增强 {amount}%")
            }
            "vocals" | "accompaniment" => return Err(oops("人声分离要算一会儿，试听不了：直接做，不满意撤销")),
            v => match Voice::from_id(v).filter(|_| yunxin_core::fields::VOICES.contains(&v)) {
                Some(x) => {
                    audio.voice = Some(v.into());
                    x.name().to_string()
                }
                None => return Err(oops(format!("mode 不认识：{v}"))),
            },
        };
        let len = c.len().min(TRY_LEN);
        let from = at.filter(|t| (c.start..c.end()).contains(t)).unwrap_or(c.start).min(c.end() - len);
        let (m0, m1) = (c.moment_at(from), c.moment_at(from + len));
        let mut x = Clip::new(c.id.clone(), c.source.clone(), 0, m0.min(m1), m0.max(m1));
        (x.reverse, x.speed) = (c.reverse, Speed::Constant(((m1 - m0).abs() as f64 / len as f64).clamp(0.1, 100.0)));
        (audio.fade_in, audio.fade_out) = (0, 0);
        x.audio = audio;
        let mut p = Project::new(16, 16, self.project().stage.fps);
        p.tracks = vec![Track { clips: vec![x], ..Track::new(Id::from("try"), TrackKind::Audio) }];
        let mut m = yunxin_export::build_mixer(&self.tools()?, &p, &self.dir).map_err(|e| oops(format!("试听没混出来：{e}")))?;
        let mut pcm = vec![0f32; yunxin_audio::frames_of(len, yunxin_audio::RATE) as usize * 2];
        m.render(0, &mut pcm);
        let dir = self.dir.join(TRY_DIR);
        std::fs::create_dir_all(&dir).map_err(|e| io_err("建不了试听文件夹", e))?;
        let stem = clip.as_str().replace(['/', '\\', ':'], "_");
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if !e.file_name().to_string_lossy().starts_with(&format!("{stem}-")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let file = dir.join(format!("{stem}-{}.wav", mode.replace(':', "_")));
        write_atomic(&file, &wav16(&pcm, 2, yunxin_audio::RATE))?;
        let ms = t0.elapsed().as_millis() as u64;
        Ok(Reply::new(
            vec![format!("试听好了：{what}，片子 {}–{}（没改片子）", fmt_time(from), fmt_time(from + len))],
            json!({ "file": file, "from": to_secs(from), "to": to_secs(from + len), "seconds": to_secs(len), "ms": ms }),
        ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn wav16_头对() {
        let b = super::wav16(&[0.0, 1.0, -1.0, 0.5], 2, 48_000);
        assert_eq!(b.len(), 44 + 8);
        assert_eq!(&b[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([b[40], b[41], b[42], b[43]]), 8);
        assert_eq!(i16::from_le_bytes([b[46], b[47]]), 32767);
        assert_eq!(yunxin_ai::tts::wav::decode(&b).map(|x| x.len()), Some(1));
    }
}
