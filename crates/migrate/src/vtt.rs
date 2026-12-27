
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    pub id: String,
    pub settings: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    pub id: String,
    pub start: f64,
    pub end: f64,
    pub settings: BTreeMap<String, String>,
    pub text: String,
    pub words: Vec<(f64, String)>,
    pub styled: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vtt {
    pub regions: Vec<Region>,
    pub style: String,
    pub cues: Vec<Cue>,
    pub problems: Vec<String>,
}

pub fn parse_ts(s: &str) -> Option<f64> {
    let s = s.trim();
    let (hms, ms) = s.split_once('.').or_else(|| s.split_once(','))?;
    let mut it = hms.split(':').rev();
    let sec: f64 = it.next()?.parse().ok()?;
    let min: f64 = it.next()?.parse().ok()?;
    let hour: f64 = it.next().map_or(Some(0.0), |h| h.parse().ok())?;
    if it.next().is_some() {
        return None;
    }
    let frac: f64 = format!("0.{ms}").parse().ok()?;
    Some(hour * 3600.0 + min * 60.0 + sec + frac)
}

fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&")
}

fn parse_payload(raw: &str) -> (String, Vec<(f64, String)>, bool) {
    let (mut text, mut words, mut styled) = (String::new(), Vec::<(f64, String)>::new(), false);
    let mut cur_ts: Option<f64> = None;
    let mut seg = String::new();
    let flush = |seg: &mut String, ts: &mut Option<f64>, words: &mut Vec<(f64, String)>| {
        if let Some(t) = *ts {
            let w = decode_entities(seg);
            if !w.is_empty() {
                words.push((t, w));
            }
        }
        seg.clear();
    };
    let mut rest = raw;
    while let Some(i) = rest.find('<') {
        let plain = &rest[..i];
        text.push_str(plain);
        seg.push_str(plain);
        match rest[i..].find('>') {
            Some(j) => {
                let tag = &rest[i + 1..i + j];
                if let Some(t) = parse_ts(tag) {
                    flush(&mut seg, &mut cur_ts, &mut words);
                    cur_ts = Some(t);
                } else {
                    styled = true;
                }
                rest = &rest[i + j + 1..];
            }
            None => {
                text.push_str(&rest[i..]);
                seg.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    text.push_str(rest);
    seg.push_str(rest);
    flush(&mut seg, &mut cur_ts, &mut words);
    (decode_entities(text.trim()), words, styled)
}

fn parse_settings(s: &str) -> BTreeMap<String, String> {
    s.split_whitespace().filter_map(|p| p.split_once(':')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

pub fn parse(text: &str) -> Vtt {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vtt::default();
    let mut blocks = text.split("\n\n").map(str::trim).filter(|b| !b.is_empty());
    match blocks.next() {
        Some(h) if h.starts_with("WEBVTT") => {}
        _ => out.problems.push("字幕文件开头不是 WEBVTT".into()),
    }
    for b in blocks {
        let lines: Vec<&str> = b.lines().collect();
        if b.starts_with("NOTE") {
            continue;
        }
        if lines[0].trim() == "STYLE" {
            out.style.push_str(&lines[1..].join("\n"));
            out.style.push('\n');
        } else if lines[0].trim() == "REGION" {
            let mut r = Region::default();
            for l in &lines[1..] {
                if let Some((k, v)) = l.split_once(':') {
                    if k.trim() == "id" {
                        r.id = v.trim().to_string();
                    } else {
                        r.settings.insert(k.trim().to_string(), v.trim().to_string());
                    }
                }
            }
            out.regions.push(r);
        } else {
            let ti = if lines[0].contains("-->") { 0 } else { 1 };
            let Some(tl) = lines.get(ti).filter(|l| l.contains("-->")) else {
                out.problems.push(format!("看不懂的字幕块：{}", lines[0]));
                continue;
            };
            let (a, rest) = tl.split_once("-->").unwrap_or(("", ""));
            let rest = rest.trim();
            let (b_str, set) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let (Some(start), Some(end)) = (parse_ts(a), parse_ts(b_str)) else {
                out.problems.push(format!("字幕时间读不出来：{tl}"));
                continue;
            };
            let (text, words, styled) = parse_payload(&lines[ti + 1..].join("\n"));
            out.cues.push(Cue {
                id: if ti == 1 { lines[0].trim().to_string() } else { String::new() },
                start,
                end,
                settings: parse_settings(set),
                text,
                words,
                styled,
            });
        }
    }
    out
}
