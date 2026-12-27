
use crate::session::{io_err, oops, write_atomic, Reply, Session};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use talk::marks::{self, Cut, Kind, Rows};
use talk::plan::{self, Piece};
use talk::transcript::{self, Row, Transcript, WordTable};
use talk::voice::{self, Voice, LONG_PAUSE};
use talk::{Char, Range};
use yunxin_core::{secs, to_secs, CueInput, Error, ErrorCode, Id, Op, Reporter, Result, Source, Speed, TrackKind, WordTime};

const HOME: &str = ".yunxin/talk";
type SaidWord = (talk::captions::Word, String);
type Heard = (Vec<Char>, Vec<String>);
pub const PAUSE_TO: f64 = 0.7;
const EDGE: f64 = 3.0;
pub const CAPTION_TRACK: &str = "口播字幕";
const RATE: usize = 16000;

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
fn clock(s: f64) -> String {
    format!("{}:{:04.1}", (s / 60.0).floor(), s % 60.0)
}
pub(crate) fn bare(s: &str) -> String {
    s.chars().filter(|c| !(c.is_whitespace() || "，。,.!！？?、：:；;“”\"'…—-".contains(*c))).collect()
}

pub(crate) struct Target {
    pub src: String,
    pub file: PathBuf,
    pub dir: PathBuf,
    pub pieces: Vec<Piece>,
    pub tracks: Vec<usize>,
    pub locked: bool,
    pub at: f64,
}

pub(crate) struct Loaded {
    pub chars: Vec<Char>,
    pub said: Vec<String>,
    pub voice: Voice,
    pub cuts: Vec<Cut>,
    pub done: Vec<Cut>,
    pub live: Vec<usize>,
    pub rows: Vec<Row>,
    pub head: f64,
    pub head_noisy: bool,
    pub plan: plan::Plan,
    pub film: Vec<Range>,
    pub cut: f64,
    pub unsure: Vec<Value>,
    wh: Vec<Option<usize>>,
    pieces: Vec<Piece>,
}

impl Loaded {
    fn at(&self, k: usize, s: f64) -> f64 {
        let p = &self.pieces[self.wh[k].unwrap_or(0)];
        p.at + (s - p.from) / p.speed
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkInput {
    pub line: usize,
    #[serde(default)]
    pub to_line: Option<usize>,
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub occurrence: Option<usize>,
    pub kind: Kind,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub keep: Option<f64>,
    #[serde(default)]
    pub force: bool,
}

fn read_i8(f: &Path) -> Result<Vec<i8>> {
    Ok(std::fs::read(f).map_err(|e| io_err(format!("读不了 {}", f.display()), e))?.into_iter().map(|b| b as i8).collect())
}
fn i8_bytes(v: &[i8]) -> Vec<u8> {
    v.iter().map(|&b| b as u8).collect()
}

fn first(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir)
        .ok()
        .and_then(|d| {
            let mut v: Vec<PathBuf> = d.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
            v.sort();
            v.into_iter().next()
        })
        .unwrap_or_else(|| dir.into())
}

impl Session {
    pub(crate) fn word_table(&self) -> Result<WordTable> {
        let Some(f) = &self.config.words_file else { return Ok(vec![]) };
        let Ok(s) = std::fs::read_to_string(f) else { return Ok(vec![]) };
        let v: serde_json::Map<String, Value> = serde_json::from_str(&s).map_err(|_| oops(format!("替换表写坏了，改好或者删掉它：{}", f.display())))?;
        Ok(v.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).filter(|(k, _)| !k.is_empty()).collect())
    }

    fn talk_dir(&self, file: &Path) -> Result<PathBuf> {
        let key = yunxin_media::file_key(file).map_err(|e| io_err(format!("读不了 {}", file.display()), e))?;
        Ok(self.dir.join(HOME).join(key))
    }

    pub(crate) fn target(&self, want: Option<&str>) -> Result<Target> {
        let p = self.project();
        let all: Vec<(usize, &yunxin_core::Clip)> =
            p.tracks.iter().enumerate().flat_map(|(ti, t)| t.clips.iter().map(move |c| (ti, c))).filter(|(_, c)| matches!(c.source, Source::Video { .. } | Source::Audio { .. })).collect();
        let src: String = match want.filter(|w| !w.is_empty()) {
            Some(w) => all
                .iter()
                .find(|(_, c)| c.id.as_str() == w)
                .or_else(|| all.iter().find(|(_, c)| c.source.path() == Some(w)))
                .and_then(|(_, c)| c.source.path())
                .map(|p| self.ear(p))
                .ok_or_else(|| oops("选中的不是视频或声音，口播请选一段真人说话的视频"))?,
            None => {
                let mut best: Vec<(String, i32, i64)> = Vec::new();
                for (_, c) in &all {
                    let Some(path) = c.source.path().map(|p| self.ear(p)) else { continue };
                    let path = path.as_str();
                    if c.reverse {
                        continue;
                    }
                    if let Some(b) = best.iter_mut().find(|b| b.0 == path) {
                        b.2 += c.len();
                        continue;
                    }
                    let video = matches!(c.source, Source::Video { .. }) || self.probe(path).is_ok_and(|m| m.video.is_some());
                    if video && self.probe(path).map_or(true, |m| m.audio.is_none()) {
                        continue;
                    }
                    let heard = self.talk_dir(&self.abs(path)).is_ok_and(|d| d.join("chars.json").exists());
                    best.push((path.to_string(), i32::from(heard) * 2 + i32::from(video), c.len()));
                }
                best.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
                best.into_iter().next().map(|b| b.0).ok_or_else(|| oops("片子里还没有带声音的视频。先把口播视频放到时间线上"))?
            }
        };
        let mut mine: Vec<(usize, &yunxin_core::Clip)> = all.iter().filter(|(_, c)| c.source.path().is_some_and(|p| self.ear(p) == src) && !c.reverse).copied().collect();

        if mine.is_empty() {
            return Err(oops("这段是倒放的，没法按说的话剪。先取消倒放"));
        }
        mine.sort_by_key(|(_, c)| c.start);
        let locked = mine.iter().any(|m| p.tracks[m.0].locked);
        mine.dedup_by(|a, b| a.1.start == b.1.start && a.1.src_in == b.1.src_in);
        let file = self.abs(&src);
        if !file.exists() {
            return Err(oops(format!("素材文件不见了：{src}")));
        }
        if self.probe(&src)?.audio.is_none() {
            return Err(oops("这段视频没有声音，口播请选一段真人说话的视频"));
        }
        let mut pieces = Vec::new();
        for (_, c) in &mine {
            let Speed::Constant(speed) = c.speed else {
                return Err(oops(format!("片段 {} 是曲线变速，没法按说的话剪", c.id)));
            };
            pieces.push(Piece { id: c.id.0.clone(), at: to_secs(c.start), end: to_secs(c.end()), from: to_secs(c.src_in), to: to_secs(c.src_out), speed });
        }
        Ok(Target {
            dir: self.talk_dir(&file)?,
            file,
            at: pieces[0].at,
            pieces,
            tracks: mine.iter().map(|m| m.0).collect(),
            locked,
            src,
        })
    }


    pub fn listen(&mut self, clip: Option<&str>, again: bool, r: &Reporter) -> Result<Reply> {
        self.listen_hot(clip, again, &[], r)
    }

    pub(crate) fn listen_hot(&mut self, clip: Option<&str>, again: bool, hot: &[String], r: &Reporter) -> Result<Reply> {
        let t = self.target(clip)?;
        if again || !t.dir.join("chars.json").exists() {
            self.hear(&t, hot, r)?;
        }
        self.show(&t)
    }

    pub(crate) fn hot_words(&self, extra: &[String]) -> String {
        let table = self.config.words_file.as_deref().map(asr::text::hotwords).unwrap_or_default();
        let mut seen: Vec<String> = Vec::new();
        for w in extra.iter().chain(&self.config.hot_words).map(|w| w.replace(',', "").trim().to_string()).chain(table.split(',').map(String::from)) {
            if !w.is_empty() && !seen.contains(&w) {
                seen.push(w);
            }
        }
        seen.truncate(100);
        seen.join(",")
    }

    fn hear(&self, t: &Target, hot: &[String], r: &Reporter) -> Result<()> {
        let mut eng = self.asr_engine(&t.dir)?;
        eng.hotwords = self.hot_words(hot);
        let _ = std::fs::remove_dir_all(&t.dir);
        std::fs::create_dir_all(&t.dir).map_err(|e| io_err("建不了缓存目录", e))?;
        r.report("听口播", 0, 1000, "取声音");
        let wav = t.dir.join("audio.wav");
        let out = Command::new(&self.tools()?.ffmpeg)
            .args(["-v", "error", "-y", "-i"])
            .arg(&t.file)
            .args(["-map", "0:a:0", "-af", "aresample=async=1:first_pts=0", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
            .arg(&wav)
            .output()
            .map_err(|e| io_err("ffmpeg 跑不起来", e))?;
        if !out.status.success() {
            return Err(oops(format!("取不出声音：{}", String::from_utf8_lossy(&out.stderr).trim())));
        }
        let x = asr::voice::read_wav(&wav).map_err(|e| oops(e.to_string()))?;
        if x.len() < RATE * 3 / 10 {
            return Err(oops("这段没有声音"));
        }
        let m = voice::measure(&x);
        write_atomic(&t.dir.join("voice.bin"), &i8_bytes(&m))?;
        write_atomic(&t.dir.join("levels.bin"), &i8_bytes(&voice::levels(&x)))?;
        let rep = r.clone();
        let job = asr::Job::with_progress(move |d, st| rep.report("听口播", (d * 1000.0) as u64, 1000, st));
        let done = std::sync::atomic::AtomicBool::new(false);
        let heard = std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::Relaxed) {
                    if r.is_cancelled() {
                        job.cancel();
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            });
            let got = asr::Engine::transcribe(&eng, &wav, &job);
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            got
        });
        let _ = std::fs::remove_file(&wav);
        let heard = heard.map_err(|e| match e {
            asr::Error::Cancelled => Error::new(ErrorCode::Cancelled, "已取消"),
            asr::Error::Other(m) => oops(format!("识别没成功：{m}")),
        })?;
        let mut chars: Vec<Char> = heard.into_iter().map(|c| Char(c.0, c.1, c.2, c.3)).collect();
        voice::refine(&mut chars, &Voice::new(m));
        if chars.is_empty() {
            return Err(oops("这段里没听到说话"));
        }
        let tr = Transcript::new(chars);
        write_atomic(&t.dir.join("chars.json"), &serde_json::to_vec(&tr).unwrap_or_default())?;
        r.report("听口播", 1000, 1000, "听好了");
        Ok(())
    }

    fn asr_engine(&self, tmp: &Path) -> Result<asr::Local> {
        let root = self.config.speech_dir.as_ref().ok_or_else(|| oops("这台电脑还没装语音识别（找不到「语音识别」文件夹），先到设置里安装"))?;
        let fa = first(&root.join("对时间模型"));
        let mut eng = asr::Local::new(&first(&root.join("程序")).join("bin"), &asr::model_dir(root), &root.join("有没有人说话/silero_vad.int8.onnx"), Some(fa.as_path()))
            .map_err(|e| oops(e.to_string()))?;
        eng.temp = std::env::temp_dir();
        let _ = tmp;
        Ok(eng)
    }


    pub(crate) fn transcript_of(&self, t: &Target) -> Result<Transcript> {
        let s = std::fs::read_to_string(t.dir.join("chars.json")).map_err(|_| oops("还没听过这段口播，先听一遍"))?;
        serde_json::from_str(&s).map_err(|e| oops(format!("听写结果坏了，重听一遍：{e}")))
    }

    pub(crate) fn load(&self, t: &Target) -> Result<Loaded> {
        let tr = self.transcript_of(t)?;
        let v = Voice::new(read_i8(&t.dir.join("voice.bin"))?);
        let levels = read_i8(&t.dir.join("levels.bin"))?;
        #[derive(Deserialize, Default)]
        struct Marks {
            #[serde(default)]
            cuts: Vec<Cut>,
        }
        let marks: Marks = std::fs::read_to_string(t.dir.join("marks.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let said = transcript::spoken(&tr.chars, &self.word_table()?, &tr.fixes);
        let chars = tr.chars;
        let ps = &t.pieces;
        let wh: Vec<Option<usize>> = chars.iter().map(|c| ps.iter().position(|p| c.mid() >= p.from - 0.001 && c.mid() < p.to + 0.001)).collect();
        let live: Vec<usize> = (0..chars.len()).filter(|&k| wh[k].is_some()).collect();
        let at = |k: usize, s: f64| {
            let p = &ps[wh[k].unwrap_or(0)];
            p.at + (s - p.from) / p.speed
        };
        let joined = |k: usize, n: usize| {
            let (a, b) = (wh[k].unwrap_or(0), wh[n].unwrap_or(0));
            a == b || (t.tracks[a] == t.tracks[b] && (ps[a].end - ps[b].at).abs() < 0.003)
        };
        let odd: Vec<Range> = voice::unheard(&levels, &chars)
            .iter()
            .flat_map(|&(a, b)| ps.iter().map(move |p| (a.max(p.from), b.min(p.to))))
            .filter(|(a, b)| b - a > 0.1)
            .collect();
        let noisy = |a: f64, b: f64| odd.iter().any(|r| r.0 < b && r.1 > a);
        let last = ps.len() - 1;
        let kept: Vec<(usize, Vec<usize>)> = tr
            .lines
            .iter()
            .enumerate()
            .map(|(i, &(a, b))| (i + 1, live.iter().copied().filter(|&k| k >= a && k <= b).collect::<Vec<_>>()))
            .filter(|(_, ids)| !ids.is_empty())
            .collect();
        let rows: Vec<Row> = kept
            .iter()
            .enumerate()
            .map(|(i, (n, ids))| {
                let k = ids[ids.len() - 1];
                let nx = kept.get(i + 1).map(|x| x.1[0]);
                let wk = wh[k].unwrap_or(0);
                let pause = match nx {
                    None => ps[last].end - at(k, chars[k].2),
                    Some(m) if joined(k, m) => at(m, chars[m].1) - at(k, chars[k].2),
                    _ => -1.0,
                };
                let noisy = match nx {
                    Some(_) if pause < 0.0 => false,
                    Some(m) if wh[m] == wh[k] => noisy(chars[k].2, chars[m].1),
                    Some(m) => noisy(chars[k].2, ps[wk].to) || noisy(ps[wh[m].unwrap_or(0)].from, chars[m].1),
                    None => noisy(chars[k].2, ps[wk].to) || last != wk,
                };
                Row { n: *n, ids: ids.clone(), pause: r3(pause), noisy }
            })
            .collect();
        let first_k = rows.first().map(|r| r.ids[0]);
        let head = first_k.map_or(0.0, |f| (at(f, chars[f].1) - ps[0].at).max(0.0));
        let head_noisy = first_k.is_some_and(|f| wh[f] != Some(0) || noisy(ps[0].from, chars[f].1));
        let in_film: HashSet<usize> = live.iter().copied().collect();
        let open = |c: &Cut| match c.after {
            None => live.iter().any(|&k| c.from.is_some_and(|f| k >= f) && c.to.is_some_and(|x| k <= x)),
            Some(a) if a < 0 => head > c.keep.unwrap_or(PAUSE_TO) / 2.0 + 0.1 && (c.force || !head_noisy),
            Some(a) => {
                in_film.contains(&(a as usize))
                    && rows.iter().any(|r| r.ids.last() == Some(&(a as usize)) && r.pause > c.keep.unwrap_or(PAUSE_TO) + 0.1 && (c.force || !r.noisy))
            }
        };
        let (cuts, done): (Vec<Cut>, Vec<Cut>) = marks.cuts.into_iter().partition(open);
        let plan = plan::plan_cuts(&chars, &live, &cuts, &v, joined, &odd);
        let film = plan::film_ranges_with_chars(&plan.ranges, ps, &chars);
        let asked = |after: i64| cuts.iter().any(|c| c.after == Some(after));
        let mut unsure = Vec::new();
        if head > LONG_PAUSE && !asked(-1) && (head_noisy || head > EDGE) {
            unsure.push(json!({ "start": r3(ps[0].at), "end": r3(ps[0].at + head), "line": 0, "reason": if head_noisy { "片头有声音没认出字" } else { "片头空得久" } }));
        }
        for (i, r) in rows.iter().enumerate() {
            let k = r.ids[r.ids.len() - 1];
            let tail = i + 1 == rows.len();
            let start = at(k, chars[k].2);
            if r.pause > LONG_PAUSE && !asked(k as i64) && (r.noisy || (tail && r.pause > EDGE)) {
                let reason = if !r.noisy { "片尾空得久" } else if tail { "片尾有声音没认出字" } else { "有声音没认出字" };
                unsure.push(json!({ "start": r3(start), "end": r3(start + r.pause), "line": r.n, "reason": reason }));
            }
        }
        let cut = film.iter().map(|(a, b)| b - a).sum();
        Ok(Loaded { chars, said, voice: v, cuts, done, live, rows, head, head_noisy, plan, film, cut, unsure, wh, pieces: ps.clone() })
    }

    fn talk_plan_id(&self, t: &Target, d: &Loaded) -> Result<String> {
        let plan = serde_json::to_vec(&(self.project(), &t.src, &d.cuts, &d.film)).map_err(|e| oops(e.to_string()))?;
        Ok(Sha256::digest(plan).iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub(crate) fn show(&self, t: &Target) -> Result<Reply> {
        let d = self.load(t)?;
        let clue = transcript::suspects(&d.chars, &d.rows, &d.voice);
        let del = marks::deleted(&d.cuts);
        let rough: HashSet<usize> = d.plan.rough.iter().filter_map(|r| d.rows.iter().find(|row| row.ids.contains(&r.char)).map(|row| row.n)).collect();
        let mut lines = Vec::new();
        let mut shown = Vec::new();
        for r in &d.rows {
            let (a, z) = (r.ids[0], r.ids[r.ids.len() - 1]);
            let write = |ids: &mut dyn Iterator<Item = &usize>| ids.map(|&k| d.said[k].as_str()).collect::<String>();
            let text = write(&mut r.ids.iter());
            let heard = transcript::text_of(&r.ids.iter().map(|&k| d.chars[k].clone()).collect::<Vec<_>>(), true);
            let mut parts: Vec<(String, bool)> = Vec::new();
            for &k in &r.ids {
                let c = del.contains(&k);
                match parts.last_mut() {
                    Some(l) if l.1 == c => l.0.push_str(&d.said[k]),
                    _ => parts.push((d.said[k].clone(), c)),
                }
            }
            let pause_to = d.cuts.iter().find(|c| c.after == Some(z as i64)).and_then(|c| c.keep);
            let mut why: Vec<String> = Vec::new();
            for c in d.cuts.iter().filter(|c| c.from.is_some() && r.ids.iter().any(|&k| c.from.is_some_and(|f| k >= f) && c.to.is_some_and(|x| k <= x))) {
                if !why.contains(&c.why().to_string()) {
                    why.push(c.why().into());
                }
            }
            let clues = clue.get(&r.n).cloned().unwrap_or_default();
            let at = r3(d.at(a, d.chars[a].1));
            shown.push(format!(
                "{}  [{}] {}{}{}{}{}",
                r.n,
                clock(at),
                parts.iter().map(|(t, c)| if *c { format!("~~{t}~~") } else { t.clone() }).collect::<String>(),
                if r.pause > LONG_PAUSE { format!("  （后面停 {:.1} 秒{}）", r.pause, pause_to.map(|k| format!("，已标压到 {k}")).unwrap_or_default()) } else { String::new() },
                if clues.is_empty() { String::new() } else { format!("  ? {}", clues.join("；")) },
                if why.is_empty() { String::new() } else { format!("  ✂ {}", why.join("；")) },
                if rough.contains(&r.n) { "  ! 这里连着说，剪了可能听得出来" } else { "" }
            ));
            let mut o = json!({
                "line": r.n, "at": at, "end": r3(d.at(z, d.chars[z].2)), "text": text,
                "parts": parts.iter().map(|(t, c)| json!({ "text": t, "cut": c })).collect::<Vec<_>>(),
                "left": write(&mut r.ids.iter().filter(|k| !del.contains(k))),
                "pause": r.pause, "why": why, "clues": clues, "rough": rough.contains(&r.n), "noisy": r.noisy,
            });
            if heard != text {
                o["heard"] = json!(heard);
            }
            if let Some(k) = pause_to {
                o["pauseTo"] = json!(k);
            }
            lines.push(o);
        }
        let name = t.src.rsplit('/').next().unwrap_or(&t.src).to_string();
        let mut out = vec![format!("{name}：{} 行，开头空 {:.1} 秒。标了要剪 {} 处，预计删 {:.1} 秒", lines.len(), d.head, d.film.len(), d.cut)];
        out.extend(shown);
        out.extend(unsure_line(&d.unsure));
        let length: f64 = t.pieces.iter().map(|p| p.end - p.at).sum();
        let end = t.pieces.iter().map(|p| p.end).fold(t.at, f64::max);
        let project = self.project();
        let locked_audio = d.film.first().is_some_and(|&(start, _)| {
            project.tracks.iter().any(|track| {
                track.locked && yunxin_core::query::track_audible(project, track) && track.clips.iter().any(|clip| {
                    !clip.disabled && !clip.audio.muted && clip.audio.volume > 0.0 && clip.source.has_audio()
                        && clip.end() > secs(start) && clip.start < secs(end)
                })
            })
        });
        Ok(Reply::new(
            out,
            json!({
                "state": "ready", "src": t.src, "name": name, "head": r3(d.head), "headNoisy": d.head_noisy, "unsure": d.unsure,
                "headTo": d.cuts.iter().find(|c| c.after == Some(-1)).and_then(|c| c.keep),
                "length": r3(length), "cut": r3(d.cut), "places": d.film.len(), "lines": lines, "at": t.at,
                "ranges": d.film, "end": end, "lockedAudio": locked_audio,
                "locked": t.locked, "planId": self.talk_plan_id(t, &d)?,
                "wordTicks": d.live.iter().filter(|&&k| !d.said[k].is_empty())
                    .map(|&k| json!({"text": d.said[k], "start": yunxin_core::secs(d.chars[k].1)})).collect::<Vec<_>>(),
                "cuts": d.cuts.iter().map(|c| json!({ "line": c.line, "kind": c.kind, "reason": c.reason })).collect::<Vec<_>>(),
            }),
        ))
    }

    pub fn read_talk(&self, clip: Option<&str>) -> Result<Reply> {
        let t = self.target(clip)?;
        if !t.dir.join("chars.json").exists() {
            return Ok(Reply::new(vec!["还没听过，先听一遍口播".into()], json!({ "state": "none", "src": t.src })));
        }
        self.show(&t)
    }

    pub fn fix_line(&mut self, clip: Option<&str>, line: usize, text: &str, remember: bool) -> Result<Reply> {
        let t = self.target(clip)?;
        let mut tr = self.transcript_of(&t)?;
        let table = self.word_table()?;
        let was = tr.said(&table);
        tr.fix_line(line, text, &table).map_err(oops)?;
        write_atomic(&t.dir.join("chars.json"), &serde_json::to_vec(&tr).unwrap_or_default())?;
        let mut shown = self.show(&t)?;
        if remember {
            let pairs = learned(&tr, line, &was, &tr.said(&table));
            shown.lines.insert(0, self.remember_words(&pairs)?);
            shown.data["remembered"] = json!(pairs);
        }
        Ok(shown)
    }

    fn remember_words(&self, pairs: &[(String, String)]) -> Result<String> {
        if pairs.is_empty() {
            return Ok("这行没改出要记的词".into());
        }
        let f = self.config.words_file.as_ref().ok_or_else(|| oops("没设替换表放哪，记不住（字已经改好了）"))?;
        let mut map: serde_json::Map<String, Value> = match std::fs::read_to_string(f) {
            Ok(s) => serde_json::from_str(&s).map_err(|_| oops(format!("替换表写坏了，改好或者删掉它：{}", f.display())))?,
            Err(_) => Default::default(),
        };
        for (a, b) in pairs {
            map.insert(a.clone(), json!(b));
        }
        write_atomic(f, serde_json::to_string_pretty(&map).unwrap_or_default().as_bytes())?;
        Ok(format!("记住了：{}，以后听到就这样写", pairs.iter().map(|(a, b)| format!("「{a}」→「{b}」")).collect::<Vec<_>>().join("、")))
    }

    fn save_marks(&self, t: &Target, d: &Loaded, made: Vec<Cut>) -> Result<()> {
        let left = marks::deleted(&made);
        if !d.live.is_empty() && d.live.iter().all(|k| left.contains(k)) {
            return Err(oops("没存：这样一个字都不剩了"));
        }
        let all: Vec<Cut> = d.done.iter().cloned().chain(made).collect();
        write_atomic(&t.dir.join("marks.json"), json!({ "cuts": all }).to_string().as_bytes())
    }

    pub fn mark(&mut self, clip: Option<&str>, cuts: &[MarkInput], pause_to: Option<f64>, add: bool) -> Result<Reply> {
        let t = self.target(clip)?;
        let d = self.load(&t)?;
        let row = |n: usize| d.rows.iter().find(|r| r.n == n);
        let mut wrong: Vec<String> = Vec::new();
        let mut made: Vec<Cut> = if add { d.cuts.clone() } else { vec![] };
        let squeeze = |made: &mut Vec<Cut>, wrong: &mut Vec<String>, line: usize, keep: f64, reason: &str, force: bool| {
            let r = row(line);
            if line != 0 && r.is_none() {
                wrong.push(format!("没有第 {line} 行"));
                return;
            }
            let after = r.map_or(-1, |r| r.ids[r.ids.len() - 1] as i64);
            let noisy = if line == 0 { d.head_noisy } else { r.is_some_and(|r| r.noisy) };
            if made.iter().any(|c| c.after == Some(after)) || (noisy && !force) {
                return;
            }
            let mut c = Cut::pause(line, reason, after, keep);
            c.force = force;
            made.push(c);
        };
        for c in cuts {
            if c.kind == Kind::Pause {
                squeeze(&mut made, &mut wrong, c.line, c.keep.or(pause_to).unwrap_or(PAUSE_TO), c.reason.as_deref().unwrap_or(""), c.force);
                continue;
            }
            let rows: Vec<&Row> = d.rows.iter().filter(|r| r.n >= c.line && r.n <= c.to_line.unwrap_or(c.line)).collect();
            if rows.is_empty() || row(c.line).is_none() {
                wrong.push(format!("没有第 {} 行", c.line));
                continue;
            }
            let (mut from, mut to) = (rows[0].ids[0], *rows[rows.len() - 1].ids.last().unwrap_or(&0));
            if let Some(q) = &c.quote {
                if rows.len() > 1 {
                    wrong.push(format!("第 {} 行：quote 只能和一行一起用，别带 toLine", c.line));
                    continue;
                }
                let shown = transcript::find_quote(&d.said, &rows[0].ids, q);
                let hits = if shown.is_empty() { transcript::find_quote(&d.chars.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), &rows[0].ids, q) } else { shown };
                let line_text: String = rows[0].ids.iter().map(|&k| d.said[k].as_str()).collect();
                if hits.is_empty() {
                    wrong.push(format!("第 {} 行里没有「{q}」，这行是「{line_text}」", c.line));
                    continue;
                }
                if hits.len() > 1 && c.occurrence.is_none() {
                    wrong.push(format!("第 {} 行里「{q}」有 {} 处，用 occurrence 说第几处", c.line, hits.len()));
                    continue;
                }
                let Some(&hit) = hits.get(c.occurrence.unwrap_or(1).saturating_sub(1)) else {
                    wrong.push(format!("第 {} 行里「{q}」只有 {} 处", c.line, hits.len()));
                    continue;
                };
                (from, to) = hit;
            }
            let mut x = Cut::delete(c.line, c.kind, c.reason.clone().unwrap_or_default(), from, to);
            x.to_line = c.to_line;
            x.quote = c.quote.clone();
            x.occurrence = c.occurrence;
            made.push(x);
        }
        if let Some(p) = pause_to {
            let del = marks::deleted(&made);
            if d.head > LONG_PAUSE && d.head <= EDGE {
                squeeze(&mut made, &mut wrong, 0, p, "开头空着", false);
            }
            let end = d.rows.last().map(|r| r.n);
            for r in &d.rows {
                if !(Some(r.n) == end && r.pause > EDGE) && r.pause > LONG_PAUSE.max(p) && r.ids.iter().any(|k| !del.contains(k)) {
                    squeeze(&mut made, &mut wrong, r.n, p, "停顿太长", false);
                }
            }
        }
        if !wrong.is_empty() {
            return Err(oops(format!("没存，先改这几处：\n{}", wrong.join("\n"))));
        }
        self.save_marks(&t, &d, made)?;
        self.show(&t)
    }

    pub fn mark_auto(&mut self, clip: Option<&str>, pause_to: f64) -> Result<Reply> {
        let t = self.target(clip)?;
        let d = self.load(&t)?;
        let rows = Rows { list: d.rows.clone(), head: d.head, head_noisy: d.head_noisy };
        let made = marks::auto_marks(&d.chars, &rows, &d.said, pause_to);
        self.save_marks(&t, &d, made)?;
        self.show(&t)
    }

    pub fn cut_talk(&mut self, clip: Option<&str>) -> Result<Reply> {
        self.cut_talk_checked(clip, None)
    }

    pub(crate) fn cut_talk_checked(&mut self, clip: Option<&str>, expected: Option<&str>) -> Result<Reply> {
        let t = self.target(clip)?;
        if t.locked {
            return Err(oops("口播这条轨道锁住了，先解锁"));
        }
        let d = self.load(&t)?;
        if let Some(id) = expected {
            if id != self.talk_plan_id(&t, &d)? {
                return Err(oops("口播标记或时间线已变化，请重新核对剪切范围"));
            }
        }
        if d.film.is_empty() {
            return Err(oops(if d.done.is_empty() { "还没标要删的地方：先在稿子上点要删的句子" } else { "标了的都已经剪掉了，没有新标的" }));
        }
        let before = to_secs(yunxin_core::duration(self.project()));
        let ops: Vec<Op> = d.film.iter().rev().map(|&(a, b)| Op::CutRange { start: secs(a), end: secs(b) }).collect();
        let notes: Vec<String> = d.film.iter().rev().map(|&r| reason_of(&d, r).chars().take(20).collect()).collect();
        self.apply_noted(&ops, &notes, "剪口播")?;
        let go = |x: f64| plan::shift(&d.film, x);
        let mut rough: Vec<Value> = Vec::new();
        let mut seen = HashSet::new();
        for r in &d.plan.rough {
            let at = r3(go(d.at(r.char, r.at)));
            if seen.insert((at * 20.0).round() as i64) {
                rough.push(json!({ "at": at, "line": d.rows.iter().find(|x| x.ids.contains(&r.char)).map(|x| x.n) }));
            }
        }
        let unsure: Vec<Value> = d
            .unsure
            .iter()
            .map(|u| {
                let mut u = u.clone();
                let (s, e) = (go(u["start"].as_f64().unwrap_or(0.0)), go(u["end"].as_f64().unwrap_or(0.0)));
                u["start"] = json!(r3(s));
                u["end"] = json!(r3(e));
                u
            })
            .filter(|u| u["end"].as_f64().unwrap_or(0.0) - u["start"].as_f64().unwrap_or(0.0) > 0.1)
            .collect();
        let mut lines = vec![format!("剪掉 {} 处，共 {:.1} 秒（{} → {}）。不满意点「撤销」", d.film.len(), d.cut, clock(before), clock(before - d.cut))];
        if !rough.is_empty() {
            lines.push(format!("有 {} 刀是连着说的，听一下顺不顺：{}", rough.len(), rough.iter().map(|r| clock(r["at"].as_f64().unwrap_or(0.0))).collect::<Vec<_>>().join("、")));
        }
        lines.extend(unsure_line(&unsure));
        Ok(Reply::new(lines, json!({ "cuts": d.film.len(), "seconds": r3(d.cut), "ranges": d.film, "rough": rough, "unsure": unsure })))
    }


    fn said_words(&self, clips: &[Id]) -> Result<(Vec<SaidWord>, Vec<Range>)> {
        let p = self.project();
        let only: HashSet<_> = clips.iter().collect();
        let speakers: Vec<&yunxin_core::Clip> = p
            .tracks
            .iter()
            .filter(|t| !t.muted && !t.hidden)
            .flat_map(|t| &t.clips)
            .filter(|c| only.is_empty() || only.contains(&c.id))
            .filter(|c| matches!(c.source, Source::Video { .. } | Source::Audio { .. }) && !c.disabled && !c.reverse && !c.audio.muted && c.audio.volume > 0.0)
            .collect();
        if !only.is_empty() && speakers.len() != only.len() {
            return Err(oops("这段没有声音（静音了、倒放了，或者不是视频和声音）"));
        }
        let mut words = Vec::new();
        let mut spans = Vec::new();
        let mut placed = HashSet::new();
        let mut known: std::collections::HashMap<String, Option<Heard>> = Default::default();
        let table = self.word_table()?;
        for c in speakers {
            let Some(ear) = c.source.path().map(|p| self.ear(p)) else { continue };
            let src = ear.as_str();
            let Speed::Constant(speed) = c.speed else {
                if !only.is_empty() {
                    return Err(oops("选中的片段有曲线变速，没法按说的话配字幕"));
                }
                continue;
            };
            if !known.contains_key(src) {
                let file = self.abs(src);
                let heard = self.talk_dir(&file).ok().and_then(|d| std::fs::read_to_string(d.join("chars.json")).ok()).and_then(|s| serde_json::from_str::<Transcript>(&s).ok());
                known.insert(src.into(), heard.map(|t| {
                    let said = transcript::spoken(&t.chars, &table, &t.fixes);
                    (t.chars, said)
                }));
            }
            let Some(Some((chars, said))) = known.get(src) else {
                if !only.is_empty() {
                    return Err(oops("选中的片段还没听过，先听一遍"));
                }
                continue;
            };
            let (at, from, to) = (to_secs(c.start), to_secs(c.src_in), to_secs(c.src_out));
            if !placed.insert(format!("{src} {} {}", r3(at), r3(from))) {
                continue;
            }
            let before = words.len();
            let go = |x: f64| at + (x.clamp(from, to) - from) / speed;
            for (k, ch) in chars.iter().enumerate() {
                if !said[k].is_empty() && ch.mid() >= from && ch.mid() < to {
                    words.push((talk::captions::Word::new(&said[k], go(ch.1), go(ch.2)), src.to_string()));
                }
            }
            if !only.is_empty() && words.len() > before {
                spans.push((at, to_secs(c.end())));
            }
        }
        if words.is_empty() {
            return Err(oops(if only.is_empty() { "还没听过口播，先听一遍" } else { "这段还没听过，或者没听到说话" }));
        }
        words.sort_by(|a, b| a.0.s.total_cmp(&b.0.s));
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        spans.dedup_by(|next, prev| {
            if next.0 > prev.1 {
                return false;
            }
            prev.1 = prev.1.max(next.1);
            true
        });
        Ok((words, spans))
    }

    pub fn captions(&mut self, clip: Option<&str>) -> Result<Reply> {
        self.captions_for(clip.map(Id::from).as_slice())
    }

    pub(crate) fn captions_for(&mut self, clips: &[Id]) -> Result<Reply> {
        let (words, spans) = self.said_words(clips)?;
        let mut groups: Vec<Vec<talk::captions::Word>> = Vec::new();
        let mut last_src: Option<String> = None;
        for (w, src) in words {
            if last_src.as_ref() != Some(&src) || groups.is_empty() {
                groups.push(vec![]);
            }
            if let Some(g) = groups.last_mut() {
                g.push(w);
            }
            last_src = Some(src);
        }
        let groups: Vec<_> = groups.iter().map(|g| talk::script::spaced(g)).collect();
        let (made, again, ids) = self.put_captions(&groups, &spans, false)?;
        Ok(Reply::new(
            vec![format!("{}，{made} 条{}", if again && clips.is_empty() { "字幕重新生成了" } else { "字幕加好了" }, if again { AGAIN } else { "" })],
            json!({ "cues": made, "cueIds": ids }),
        ))
    }

    pub fn script_captions(&mut self, text: &str, clip: Option<&str>, dry: bool) -> Result<Reply> {
        self.script_captions_for(text, clip.map(Id::from).as_slice(), dry, None)
    }

    pub(crate) fn script_captions_for(&mut self, text: &str, clips: &[Id], dry: bool, expected: Option<&str>) -> Result<Reply> {
        if text.trim().is_empty() {
            return Err(oops("把稿子贴进来（text）"));
        }
        let (words, spans) = self.said_words(clips)?;
        let heard: Vec<talk::captions::Word> = words.into_iter().map(|w| w.0).collect();
        let plan = serde_json::to_vec(&(self.project(), text, clips, &heard, &spans)).map_err(|e| oops(e.to_string()))?;
        let plan_id: String = Sha256::digest(plan).iter().map(|byte| format!("{byte:02x}")).collect();
        if expected.is_some_and(|id| id != plan_id) {
            return Err(oops("稿子、片段或工程有变化，请重新试配字幕"));
        }
        let m = talk::script::check_script(text, &heard).map_err(|e| oops(e.to_string()))?;
        let (made, again, ids) = self.put_captions(&m.lines, &spans, dry)?;
        let few = |list: &[String]| list.iter().take(3).map(|x| if x.chars().count() > 20 { format!("「{}…」", x.chars().take(20).collect::<String>()) } else { format!("「{x}」") }).collect::<String>();
        let mut lines = vec![if dry {
            format!("照稿子能配 {made} 条字幕，对上了 {}%（还没放上去）", (m.ratio * 100.0).round())
        } else {
            format!("照稿子配好了 {made} 条字幕{}", if again { AGAIN } else { "" })
        }];
        if !m.missed.is_empty() {
            lines.push(format!("稿子上有 {} 处没听到说，没写进去：{}", m.missed.len(), few(&m.missed)));
        }
        if !m.extra.is_empty() {
            lines.push(format!("有 {} 处说了稿子上没有的，照听到的写了：{}", m.extra.len(), few(&m.extra)));
        }
        Ok(Reply::new(lines, json!({ "cues": made, "cueIds": ids, "planId": plan_id, "ratio": r3(m.ratio), "missed": m.missed, "extra": m.extra, "dry": dry })))
    }

    fn put_captions(&mut self, groups: &[Vec<talk::captions::Word>], spans: &[Range], dry: bool) -> Result<(usize, bool, Vec<Id>)> {
        let p = self.project();
        let old = p.tracks.iter().find(|t| t.kind == TrackKind::Caption && t.name == CAPTION_TRACK);
        if old.is_some_and(|t| t.locked) {
            return Err(oops("字幕轨锁住了，先解锁"));
        }
        let mut windows: Vec<_> = spans.iter().map(|&(a, b)| (secs(a), secs(b))).collect();
        let mut remove = Vec::new();
        if windows.is_empty() {
            windows.push((0, i64::MAX));
        } else if let Some(t) = old {
            for c in &t.clips {
                let mid = to_secs(c.start + c.len() / 2);
                if spans.iter().any(|&(a, b)| mid >= a && mid < b) {
                    if c.link.is_some() {
                        return Err(oops("要替换的字幕已编组，先取消编组再重新识别"));
                    }
                    remove.push(c.id.clone());
                } else {
                    for (start, end) in &mut windows {
                        if c.start < *start {
                            *start = (*start).max(c.end());
                        } else {
                            *end = (*end).min(c.start);
                        }
                    }
                }
            }
        }
        let rules = talk::captions::Rules::default();
        let mut cues = Vec::new();
        for group in groups {
            let mut rest = group.as_slice();
            for (i, &(lo, hi)) in windows.iter().enumerate() {
                let count = spans.get(i + 1).map_or(rest.len(), |next| rest.partition_point(|w| w.s < next.0));
                let (part, tail) = rest.split_at(count);
                rest = tail;
                for c in talk::captions::cues_of(part, &rules) {
                    let start = secs(c.start).max(lo);
                    let end = secs(c.end).max(secs(c.start).saturating_add(1)).min(hi);
                    cues.push((start, end, c));
                }
            }
        }
        if cues.is_empty() {
            return Err(oops("这段没听到说话，字幕没动"));
        }
        cues.sort_by_key(|c| c.0);
        let made = cues.len();
        let mut input = Vec::with_capacity(made);
        for (i, (start, end, c)) in cues.iter().enumerate() {
            let start = *start;
            let end = cues.get(i + 1).map_or(*end, |next| (*end).min(next.0));
            if start >= end {
                return Err(oops("新字幕和已有字幕或其他片段重叠，调整选区后再试"));
            }
            let words = c.words.iter().enumerate().map(|(j, w)| WordTime {
                text: w.0.clone(), start: secs(w.1).clamp(start, end), end: c.words.get(j + 1).map_or(end, |n| secs(n.1)).clamp(start, end),
            }).collect();
            input.push(CueInput { start, end, text: c.words.iter().map(|w| w.0.as_str()).collect(), words, second: None });
        }
        if dry {
            return Ok((made, false, vec![]));
        }
        let again = old.is_some();
        let mut ops = Vec::new();
        let track = match old {
            Some(t) => t.id.clone(),
            None => {
                let id = Id((1..).map(|n| format!("cap{n}")).find(|x| !p.id_taken(x)).unwrap_or_default());
                ops.push(Op::AddTrack { kind: TrackKind::Caption, at: None, name: CAPTION_TRACK.into(), id: Some(id.clone()) });
                id
            }
        };
        if spans.is_empty() || !again {
            ops.push(Op::SetCues { track, cues: input });
        } else {
            if !remove.is_empty() {
                ops.push(Op::Delete { clips: remove, ripple: false });
            }
            ops.extend(input.into_iter().map(|cue| Op::AddCue { track: track.clone(), cue, id: None }));
        }
        let created = self.apply(&ops, "生成字幕")?;
        Ok((made, again, created.into_iter().skip(usize::from(!again)).collect()))
    }

    pub fn two_lines(&mut self, track: Option<&str>, lines: Option<&[talk::two::TwoLine]>, off: bool, brain: Option<&dyn crate::auto::Brain>) -> Result<Reply> {
        self.two_lines_for(track, &[], lines, off, brain)
    }

    pub(crate) fn two_lines_for(&mut self, track: Option<&str>, cue_ids: &[Id], lines: Option<&[talk::two::TwoLine]>, off: bool, brain: Option<&dyn crate::auto::Brain>) -> Result<Reply> {
        let p = self.project();
        let t = match track {
            Some(id) => p.tracks.iter().find(|t| t.id.as_str() == id && t.kind == TrackKind::Caption).ok_or_else(|| Error::not_found(format!("找不到字幕轨 {id}")))?,
            None => p
                .tracks
                .iter()
                .find(|t| t.kind == TrackKind::Caption && t.name == CAPTION_TRACK && !t.clips.is_empty())
                .or_else(|| p.tracks.iter().find(|t| t.kind == TrackKind::Caption && !t.clips.is_empty()))
                .ok_or_else(|| oops("还没有字幕，先点「加字幕」"))?,
        };
        if t.clips.is_empty() {
            return Err(oops("这条字幕轨还是空的"));
        }
        if t.locked {
            return Err(oops("字幕轨锁住了，先解锁"));
        }
        let only: HashSet<_> = cue_ids.iter().collect();
        let rows: Vec<talk::two::TwoLine> = t
            .clips
            .iter()
            .filter(|c| only.is_empty() || only.contains(&c.id))
            .filter_map(|c| match &c.source {
                Source::Cue(q) => Some(talk::two::TwoLine { id: c.id.0.clone(), text: q.text.trim().to_string(), two: q.second.clone().unwrap_or_default() }),
                _ => None,
            })
            .collect();
        if !only.is_empty() && rows.len() != only.len() {
            return Err(oops("字幕有变化，重新选择后再试"));
        }
        if off {
            let ops: Vec<Op> = rows.iter().filter(|r| !r.two.is_empty()).map(|r| Op::EditCue { clip: r.id.as_str().into(), text: None, words: None, second: Some(String::new()) }).collect();
            if ops.is_empty() {
                return Err(oops("这条字幕没有第二行"));
            }
            self.apply(&ops, "去掉双语")?;
            return Ok(Reply::new(vec!["第二行去掉了".into()], json!({ "cues": ops.len() })));
        }
        let all: String = rows.iter().map(|r| r.text.as_str()).collect();
        let to = if talk::two::is_chinese(&all) { talk::two::Lang::En } else { talk::two::Lang::Zh };
        let todo: Vec<&talk::two::TwoLine> = rows.iter().filter(|r| !r.text.is_empty() && talk::two::is_chinese(&r.text) == (to == talk::two::Lang::En)).collect();
        if todo.is_empty() {
            return Err(oops("字幕已经是要翻成的那种话了，不用翻"));
        }
        let made: Vec<talk::two::TwoLine> = match (lines, brain) {
            (Some(l), _) => l.to_vec(),
            (None, Some(b)) => {
                let texts: Vec<String> = todo.iter().map(|r| r.text.clone()).collect();
                let got = b.translate(&texts, to).map_err(|e| oops(format!("AI 没翻成（{e}），字幕没动")))?;
                todo.iter().zip(got).map(|(r, two)| talk::two::TwoLine { two, ..(*r).clone() }).collect()
            }
            (None, None) => {
                return Err(oops("需要 AI：请先在「设置 → AI 模型与密钥」配置翻译接口，再添加双语字幕。"));
            }
        };
        let said: std::collections::HashMap<(&str, &str), String> = made.iter().map(|l| ((l.id.as_str(), l.text.trim()), l.two.split_whitespace().collect::<Vec<_>>().join(" "))).collect();
        let ops: Vec<Op> = rows
            .iter()
            .filter_map(|r| said.get(&(r.id.as_str(), r.text.as_str())).filter(|t| !t.is_empty()).map(|t| Op::EditCue { clip: r.id.as_str().into(), text: None, words: None, second: Some(t.clone()) }))
            .collect();
        if ops.is_empty() {
            return Err(oops("译文跟现在的字幕对不上（字幕改过了？），再来一次"));
        }
        let n = ops.len();
        self.apply(&ops, "双语字幕")?;
        Ok(Reply::new(vec![format!("{n} 条字幕加上了{}", if to == talk::two::Lang::En { "英文" } else { "中文" })], json!({ "cues": n, "to": if to == talk::two::Lang::En { "en" } else { "zh" } })))
    }
}

fn learned(tr: &Transcript, line: usize, was: &[String], now: &[String]) -> Vec<(String, String)> {
    let Some(&(a, b)) = line.checked_sub(1).and_then(|i| tr.lines.get(i)) else { return vec![] };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut k = a;
    while k <= b {
        if was[k] == now[k] {
            k += 1;
            continue;
        }
        let (mut x, mut y) = (k, k);
        while y < b && was[y + 1] != now[y + 1] {
            y += 1;
        }
        k = y + 1;
        let raw = |x: usize, y: usize| tr.chars[x..=y].iter().map(|c| c.0.as_str()).collect::<String>();
        while raw(x, y).chars().count() < 2 && (x > a || y < b) {
            if x > a {
                x -= 1;
            } else {
                y += 1;
            }
        }
        let (from, to) = (raw(x, y), bare(&now[x..=y].concat()));
        if from != to && !to.is_empty() && from.chars().count() <= 8 && !out.iter().any(|p| p.0 == from) {
            out.push((from, to));
        }
    }
    out
}

const AGAIN: &str = "。之前手动改过的字可以点「撤销」找回";

fn reason_of(d: &Loaded, (a, b): Range) -> String {
    let inside = |x: f64| x >= a - 0.001 && x <= b + 0.001;
    let mut why: Vec<String> = Vec::new();
    for c in &d.cuts {
        let hit = match (c.from, c.to, c.after) {
            (Some(f), Some(t), _) => (f..=t).any(|k| d.wh[k].is_some() && inside(d.at(k, d.chars[k].mid()))),
            (_, _, Some(k)) if k >= 0 => {
                let k = k as usize;
                let s = d.at(k, d.chars[k].2);
                let e = d.chars.get(k + 1).filter(|_| d.wh.get(k + 1).is_some_and(|w| w.is_some())).map_or(s + 60.0, |n| d.at(k + 1, n.1));
                s < b && e > a
            }
            (_, _, Some(_)) => a <= d.pieces[0].at + 0.001,
            _ => false,
        };
        if hit && !why.iter().any(|w| w == c.why()) {
            why.push(c.why().to_string());
        }
    }
    if why.is_empty() { "口误".into() } else { why.join("；") }
}

fn unsure_line(list: &[Value]) -> Vec<String> {
    if list.is_empty() {
        return vec![];
    }
    let each: Vec<String> = list
        .iter()
        .map(|u| format!("{}–{}（{}）", clock(u["start"].as_f64().unwrap_or(0.0)), clock(u["end"].as_f64().unwrap_or(0.0)), u["reason"].as_str().unwrap_or("")))
        .collect();
    vec![format!("有 {} 段拿不准，没剪，听了再定：{}", list.len(), each.join("、"))]
}


#[cfg(test)]
mod tests {
    use crate::{Config, Session};

    #[test]
    fn 热词_这次给的和设置里的在前_替换表的跟着_去重() {
        let dir = std::env::temp_dir().join(format!("yx-eng-hot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let words = dir.with_extension("json");
        std::fs::write(&words, r#"{"云新": "星河租车", "完车": "还车", "A,B": "A,B"}"#).unwrap();
        let config = Config { words_file: Some(words.clone()), hot_words: vec!["小李".into()], ..Default::default() };
        let s = Session::create(&dir, "", config).unwrap();
        assert_eq!(s.hot_words(&["星河租车".into()]), "星河租车,小李,还车,AB");
        let s2 = Session { config: Config::default(), ..s };
        assert_eq!(s2.hot_words(&["星河租车".into()]), "星河租车");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_file(&words).unwrap();
    }
}
