
use crate::session::{io_err, oops, write_atomic, Reply, Session};
use serde_json::{json, Value};
use std::path::Path;
use yunxin_core::{CueInput, DraftFont, Id, Op, Result, Source, TrackKind, Us};

#[derive(Clone, Debug, PartialEq)]
pub struct SubCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

fn ts(s: &str) -> Option<f64> {
    let s = s.trim();
    let (hms, frac) = s.split_once(['.', ',']).unwrap_or((s, "0"));
    let parts: Vec<f64> = hms.split(':').map(|x| x.trim().parse::<f64>().ok()).collect::<Option<_>>()?;
    let (h, m, sec) = match parts[..] {
        [h, m, s] => (h, m, s),
        [m, s] => (0.0, m, s),
        _ => return None,
    };
    let frac: f64 = format!("0.{}", frac.trim()).parse().ok()?;
    (m < 60.0 && sec < 60.0).then_some(h * 3600.0 + m * 60.0 + sec + frac)
}

fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut skip: Option<char> = None;
    for c in s.chars() {
        match (skip, c) {
            (None, '<') => skip = Some('>'),
            (None, '{') => skip = Some('}'),
            (Some(end), c) if c == end => skip = None,
            (Some(_), _) => {}
            (None, c) => out.push(c),
        }
    }
    out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

pub fn parse_subs(text: &str) -> std::result::Result<(Vec<SubCue>, Vec<String>), String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks: Vec<Vec<&str>> = vec![Vec::new()];
    for l in text.lines() {
        if l.trim().is_empty() {
            blocks.push(Vec::new());
        } else {
            blocks.last_mut().unwrap().push(l);
        }
    }
    let (mut cues, mut bad) = (Vec::new(), Vec::new());
    for b in blocks.iter().filter(|b| !b.is_empty()) {
        if b[0].starts_with("NOTE") || b[0].starts_with("STYLE") || b[0].starts_with("REGION") || b[0].starts_with("WEBVTT") {
            continue;
        }
        let Some(ti) = b.iter().position(|l| l.contains("-->")) else { continue };
        let (a, rest) = b[ti].split_once("-->").unwrap_or_default();
        let z = rest.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (ts(a), ts(z)) else {
            bad.push(format!("时间读不出来：{}", b[ti].trim()));
            continue;
        };
        let words = plain(&b[ti + 1..].join("\n"));
        if end > start && !words.is_empty() {
            cues.push(SubCue { start, end, text: words });
        }
    }
    if cues.is_empty() {
        return Err("这个文件里没读到字幕（要 .srt 或 .vtt 的字幕文件）".into());
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    for i in 1..cues.len() {
        if cues[i - 1].end > cues[i].start {
            cues[i - 1].end = cues[i].start.max(cues[i - 1].start + 0.001);
        }
    }
    Ok((cues, bad))
}

fn us(s: f64) -> Us {
    (s * 1e6).round() as Us
}

pub const FONT_EXT: [&str; 6] = ["ttf", "otf", "ttc", "otc", "woff", "woff2"];

impl Session {
    fn caption_track(&self, track: Option<&str>) -> Result<usize> {
        let p = self.project();
        let i = match track {
            Some(id) => p.tracks.iter().position(|t| t.id.as_str() == id && t.kind == TrackKind::Caption).ok_or_else(|| oops(format!("找不到字幕轨 {id}")))?,
            None => p
                .tracks
                .iter()
                .position(|t| t.kind == TrackKind::Caption && t.name == crate::koubo::CAPTION_TRACK && !t.clips.is_empty())
                .or_else(|| p.tracks.iter().position(|t| t.kind == TrackKind::Caption && !t.clips.is_empty()))
                .ok_or_else(|| oops("还没有字幕，先点「加字幕」"))?,
        };
        Ok(i)
    }

    pub fn import_captions(&mut self, path: &str, track: Option<&str>, at: f64) -> Result<Reply> {
        let file = self.abs(path);
        let raw = std::fs::read(&file).map_err(|e| io_err(format!("读不了字幕文件 {}", file.display()), e))?;
        let text = String::from_utf8(raw).map_err(|_| oops("字幕文件不是 UTF-8 的字（用记事本另存成 UTF-8 再导）"))?;
        let (cues, bad) = parse_subs(&text).map_err(oops)?;
        let off = us(at.max(0.0));
        let input: Vec<CueInput> = cues.iter().map(|c| CueInput { start: off + us(c.start), end: off + us(c.end), text: c.text.clone(), words: Vec::new(), second: None }).collect();
        let p = self.project();
        let mut ops = Vec::new();
        let (id, name) = match track {
            Some(id) => {
                let t = p.tracks.iter().find(|t| t.id.as_str() == id && t.kind == TrackKind::Caption).ok_or_else(|| oops(format!("找不到字幕轨 {id}")))?;
                if t.locked {
                    return Err(oops("字幕轨锁住了，先解锁"));
                }
                (t.id.clone(), t.name.clone())
            }
            None => {
                let id = Id((1..).map(|n| format!("cap{n}")).find(|x| !p.id_taken(x)).unwrap_or_default());
                let name = file.file_stem().map(|s| s.to_string_lossy().chars().take(40).collect::<String>()).unwrap_or_default();
                ops.push(Op::AddTrack { kind: TrackKind::Caption, at: None, name: name.clone(), id: Some(id.clone()) });
                (id, name)
            }
        };
        let n = input.len();
        ops.push(Op::SetCues { track: id.clone(), cues: input });
        self.apply(&ops, "导入字幕")?;
        let mut lines = vec![format!("导入了 {n} 条字幕，放在「{}」", if name.is_empty() { "字幕" } else { &name })];
        if !bad.is_empty() {
            lines.push(format!("有 {} 处读不懂，跳过了：{}", bad.len(), bad.iter().take(3).cloned().collect::<Vec<_>>().join("；")));
        }
        Ok(Reply::new(lines, json!({ "track": id.0, "cues": n, "skipped": bad })))
    }

    pub fn translate_captions(&mut self, track: Option<&str>, to: &str, lines: Option<&[String]>, brain: Option<&dyn crate::auto::Brain>) -> Result<Reply> {
        let lang = talk::two::Lang::of(to).ok_or_else(|| oops(format!("不认识要翻成的语言 {to}")))?;
        let ti = self.caption_track(track)?;
        let p = self.project();
        let t = &p.tracks[ti];
        let rows: Vec<(Us, Us, String)> = t
            .clips
            .iter()
            .filter_map(|c| match &c.source {
                Source::Cue(q) if !q.text.trim().is_empty() => Some((c.start, c.end(), q.text.trim().to_string())),
                _ => None,
            })
            .collect();
        if rows.is_empty() {
            return Err(oops("这条字幕轨还是空的"));
        }
        let texts: Vec<String> = rows.iter().map(|r| r.2.clone()).collect();
        let got: Vec<String> = match (lines, brain) {
            (Some(l), _) if l.len() == texts.len() => l.to_vec(),
            (Some(l), _) => return Err(oops(format!("译文要 {} 条（跟字幕一条对一条），给了 {} 条", texts.len(), l.len()))),
            (None, Some(b)) => b.translate(&texts, lang).map_err(|e| oops(format!("AI 没翻成（{e}），字幕没动")))?,
            (None, None) => return Err(oops("需要 AI：请先在「设置 → AI 模型与密钥」配置翻译接口，再翻译字幕。")),
        };
        if got.len() != texts.len() || got.iter().any(|g| g.trim().is_empty()) {
            return Err(oops("译文条数不对或有空的，字幕没动，再来一次"));
        }
        let style = t.caption_style.clone();
        let name: String = format!("{}（{}）", if t.name.is_empty() { "字幕" } else { &t.name }, lang.native()).chars().take(40).collect();
        let id = Id((1..).map(|n| format!("cap{n}")).find(|x| !p.id_taken(x)).unwrap_or_default());
        let cues: Vec<CueInput> = rows.iter().zip(&got).map(|((a, b, _), g)| CueInput { start: *a, end: *b, text: g.trim().to_string(), words: Vec::new(), second: None }).collect();
        let n = cues.len();
        let mut ops = vec![Op::AddTrack { kind: TrackKind::Caption, at: Some(ti + 1), name: name.clone(), id: Some(id.clone()) }];
        if let Some(s) = style {
            ops.push(Op::SetTrack { track: id.clone(), path: "/caption_style".into(), value: serde_json::to_value(s).unwrap_or(Value::Null) });
        }
        ops.push(Op::SetCues { track: id.clone(), cues });
        self.apply(&ops, "翻译字幕")?;
        Ok(Reply::new(vec![format!("{n} 条字幕翻成了{}，放在上面新的一条「{name}」", lang.name())], json!({ "track": id.0, "cues": n, "to": lang.code() })))
    }

    pub fn add_font(&mut self, path: &str) -> Result<Reply> {
        let file = self.abs(path);
        let name = file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !FONT_EXT.contains(&ext.as_str()) {
            return Err(oops(format!("「{name}」不是字体文件（要 {}）", FONT_EXT.join("、"))));
        }
        let raw = std::fs::read(&file).map_err(|e| io_err(format!("读不了字体文件 {}", file.display()), e))?;
        let families = yunxin_render_text::FontLib::new().load_bytes(&name, raw.clone()).map_err(|e| oops(format!("这个字体文件读不懂：{e}")))?;
        let family = families[0].clone();
        let p = self.project();
        let inside = Path::new(path).is_relative() && !Path::new(path).components().any(|c| matches!(c, std::path::Component::ParentDir));
        let same = if inside { Some(path.replace('\\', "/")) } else { p.fonts.iter().find(|f| std::fs::read(self.abs(&f.file)).is_ok_and(|b| b == raw)).map(|f| f.file.clone()) };
        let rel = match same {
            Some(r) => r,
            None => {
                let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "字体".into());
                let rel = (1..)
                    .map(|n| if n == 1 { format!("assets/fonts/{stem}.{ext}") } else { format!("assets/fonts/{stem} {n}.{ext}") })
                    .find(|r| !self.abs(r).exists())
                    .unwrap_or_default();
                let dst = self.abs(&rel);
                std::fs::create_dir_all(dst.parent().unwrap_or(&self.dir)).map_err(|e| io_err("建不了 assets/fonts", e))?;
                write_atomic(&dst, &raw)?;
                rel
            }
        };
        let mut fonts: Vec<DraftFont> = p.fonts.iter().filter(|f| f.family != family).cloned().collect();
        fonts.push(DraftFont { family: family.clone(), file: rel.clone() });
        self.apply(&[Op::SetProject { path: "/fonts".into(), value: serde_json::to_value(&fonts).unwrap_or(Value::Null) }], "加字体")?;
        Ok(Reply::new(vec![format!("字体「{family}」加进这个草稿了，跟着草稿走（打包搬家也带上）")], json!({ "family": family, "file": rel, "families": families })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_and_vtt() {
        let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>大家好</i>\r\n\r\n2\r\n00:00:02,400 --> 00:00:04,000 X1:10\r\n{\\an8}今天看车\r\n第二行\r\n\r\n3\r\n坏的 --> 时间\r\n字\r\n";
        let (c, bad) = parse_subs(srt).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], SubCue { start: 1.0, end: 2.4, text: "大家好".into() }, "压着后一条的截短");
        assert_eq!(c[1].text, "今天看车\n第二行");
        assert_eq!(bad.len(), 1);
        let vtt = "WEBVTT\n\nNOTE 说明\n--> 不是字幕\n\nSTYLE\n::cue { color: red }\n\nc1\n00:01.000 --> 00:02.000 align:center\n<00:01.000>你<00:01.500>好 &amp; 再见\n\n01:00:00.000 --> 01:00:01.000\nHello\n";
        let (c, bad) = parse_subs(vtt).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], SubCue { start: 1.0, end: 2.0, text: "你好 & 再见".into() });
        assert_eq!(c[1].start, 3600.0);
        assert!(parse_subs("随便一段字").is_err());
        assert_eq!(ts("00:00:61,000"), None, "秒不能过 60");
    }
}
