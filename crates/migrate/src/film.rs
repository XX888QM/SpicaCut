
use crate::css::{self, Decl, Sheet};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Video,
    Image,
    Audio,
    Page,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VolPoint {
    pub t: f64,
    pub v: f64,
    pub ease: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnOverride {
    pub fade: Option<(f64, f64)>,
    pub volume: Vec<VolPoint>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilmClip {
    pub kind: ClipKind,
    pub tag: String,
    pub id: String,
    pub src: String,
    pub t_in: f64,
    pub t_out: Option<f64>,
    pub stream: Option<u32>,
    pub at: f64,
    pub speed: f64,
    pub reverse: bool,
    pub volume: f64,
    pub disabled: bool,
    pub size: Option<(f64, f64)>,
    pub classes: Vec<String>,
    pub style: Vec<Decl>,
    pub own: OwnOverride,
    pub page_overrides: Vec<Value>,
    pub attrs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CaptionRef {
    pub src: String,
    pub lang: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilmTrack {
    pub hidden: bool,
    pub muted: bool,
    pub locked: bool,
    pub attrs: BTreeMap<String, String>,
    pub clips: Vec<FilmClip>,
    pub captions: Option<CaptionRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub stage: (u32, u32),
    pub sheet: Sheet,
    pub tracks: Vec<FilmTrack>,
    pub problems: Vec<String>,
}

fn split_src(src: &str) -> (String, &str) {
    let (p, frag) = src.split_once('#').unwrap_or((src, ""));
    (pct_decode(p), frag)
}

pub(crate) fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn parse_overrides(raw: &str, id: &str, problems: &mut Vec<String>) -> (OwnOverride, Vec<Value>) {
    let mut own = OwnOverride::default();
    let mut page = Vec::new();
    let list: Vec<Value> = match serde_json::from_str(raw) {
        Ok(Value::Array(a)) => a,
        _ => {
            problems.push(format!("片段「{id}」的 overrides 不是合法的 JSON 列表，整条没读"));
            return (own, page);
        }
    };
    for e in list {
        if e.get("at").is_some() {
            page.push(e);
            continue;
        }
        if let Some(f) = e.get("fade").and_then(Value::as_array) {
            let n = |i: usize| f.get(i).and_then(Value::as_f64).unwrap_or(0.0);
            own.fade = Some((n(0), n(1)));
        }
        if let Some(v) = e.get("volume").and_then(Value::as_array) {
            for p in v {
                let a = p.as_array();
                let t = a.and_then(|a| a.first()).and_then(Value::as_f64);
                let g = a.and_then(|a| a.get(1)).and_then(Value::as_f64);
                if let (Some(t), Some(v)) = (t, g) {
                    own.volume.push(VolPoint { t, v, ease: a.and_then(|a| a.get(2)).and_then(Value::as_str).map(str::to_string) });
                }
            }
        }
    }
    (own, page)
}

fn parse_clip(el: ElementRef, problems: &mut Vec<String>) -> Option<FilmClip> {
    let v = el.value();
    let tag = v.name().to_string();
    let kind = match tag.as_str() {
        "video" => ClipKind::Video,
        "img" => ClipKind::Image,
        "audio" => ClipKind::Audio,
        "iframe" => ClipKind::Page,
        other => {
            problems.push(format!("轨道里有不认得的元素 <{other}>，没导入"));
            return None;
        }
    };
    let Some(raw_src) = v.attr("src") else {
        problems.push(format!("<{tag}> 没写 src，没导入"));
        return None;
    };
    let (src, frag) = split_src(raw_src);
    let (mut t_in, mut t_out, mut stream) = (0.0, None, None);
    for kv in frag.split('&') {
        match kv.split_once('=') {
            Some(("t", r)) => {
                let (a, b) = r.split_once(',').unwrap_or((r, ""));
                t_in = a.trim().parse().unwrap_or(0.0);
                t_out = b.trim().parse().ok();
            }
            Some(("track", n)) => stream = n.trim().parse().ok(),
            _ => {}
        }
    }
    let id = v.attr("id").map(str::to_string).unwrap_or_else(|| src.rsplit('/').next().unwrap_or(&src).to_string());
    let num = |name: &str, d: f64| v.attr(name).and_then(|s| s.trim().parse::<f64>().ok()).unwrap_or(d);
    let muted = v.attr("muted").is_some();
    let size = v.attr("size").and_then(|s| {
        let (w, h) = s.split_once(['x', 'X'])?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    });
    let (own, page_overrides) = match v.attr("overrides") {
        Some(raw) => parse_overrides(raw, &id, problems),
        None => (OwnOverride::default(), Vec::new()),
    };
    const KNOWN: [&str; 12] = ["id", "src", "at", "disabled", "speed", "reverse", "volume", "muted", "size", "class", "style", "overrides"];
    let attrs = v.attrs().filter(|(k, _)| !KNOWN.contains(k)).map(|(k, val)| (k.to_string(), val.to_string())).collect();
    Some(FilmClip {
        kind,
        tag,
        id,
        src,
        t_in,
        t_out,
        stream,
        at: num("at", 0.0),
        speed: num("speed", 1.0),
        reverse: v.attr("reverse").is_some(),
        volume: if muted { 0.0 } else { num("volume", 1.0) },
        disabled: v.attr("disabled").is_some(),
        size,
        classes: v.attr("class").unwrap_or("").split_whitespace().map(str::to_string).collect(),
        style: css::parse_decls(v.attr("style").unwrap_or("")),
        own,
        page_overrides,
        attrs,
    })
}

pub fn parse_film(html: &str) -> Film {
    let doc = Html::parse_document(html);
    let mut problems = Vec::new();
    let sel = |s: &str| Selector::parse(s).expect("常量选择器");
    let mut stage = (1920u32, 1080u32);
    for m in doc.select(&sel("meta[name=viewport]")) {
        let c = m.value().attr("content").unwrap_or("");
        let get = |k: &str| c.split(',').find_map(|p| p.trim().strip_prefix(k)?.trim_start_matches('=').trim().parse::<u32>().ok());
        if let (Some(w), Some(h)) = (get("width"), get("height")) {
            stage = (w, h);
        }
    }
    let mut sheet = Sheet::default();
    for s in doc.select(&sel("style")) {
        css::sheet_into(&mut sheet, &s.text().collect::<String>());
    }
    if doc.select(&sel("script")).next().is_some() {
        problems.push("草稿里有 <script>，现版规定不该有，没处理".into());
    }
    let mut tracks = Vec::new();
    for sec in doc.select(&sel("body > section")) {
        let v = sec.value();
        let mut t = FilmTrack {
            hidden: v.attr("hidden").is_some(),
            muted: v.attr("muted").is_some(),
            locked: v.attr("locked").is_some(),
            ..FilmTrack::default()
        };
        for (k, val) in v.attrs() {
            if !matches!(k, "hidden" | "muted" | "locked") {
                t.attrs.insert(k.to_string(), val.to_string());
            }
        }
        for child in sec.children().filter_map(ElementRef::wrap) {
            let cv = child.value();
            if cv.name() == "track" {
                let kind = cv.attr("kind").unwrap_or("captions");
                if kind == "captions" || kind == "subtitles" {
                    t.captions = Some(CaptionRef {
                        src: split_src(cv.attr("src").unwrap_or("")).0,
                        lang: cv.attr("srclang").unwrap_or("").to_string(),
                        label: cv.attr("label").unwrap_or("").to_string(),
                    });
                } else {
                    problems.push(format!("轨道里有 <track kind=\"{kind}\">，只认字幕，没导入"));
                }
            } else if let Some(c) = parse_clip(child, &mut problems) {
                t.clips.push(c);
            }
        }
        tracks.push(t);
    }
    if tracks.is_empty() {
        problems.push("草稿里一条轨道（<section>）都没有".into());
    }
    Film { stage, sheet, tracks, problems }
}

pub fn computed_style(film: &Film, c: &FilmClip) -> (Vec<Decl>, Vec<String>) {
    let mut hits: Vec<(u32, usize, &Vec<Decl>)> = Vec::new();
    let mut complex = Vec::new();
    for (i, r) in film.sheet.rules.iter().enumerate() {
        match css::selector_matches(&r.selector, &c.tag, &c.id, &c.classes) {
            Ok(Some(spec)) => hits.push((spec, i, &r.decls)),
            Ok(None) => {}
            Err(()) => complex.push(r.selector.clone()),
        }
    }
    hits.sort_by_key(|h| (h.0, h.1));
    let mut out: Vec<Decl> = hits.into_iter().flat_map(|h| h.2.iter().cloned()).collect();
    out.extend(c.style.iter().cloned());
    (out, complex)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"<!doctype html><html><head><meta name="viewport" content="width=1080, height=1920">
<style>.card { object-fit: cover; opacity: .5 } video { opacity: 1 }</style></head><body>
<section><video id="a" class="card" src="assets/%E4%B8%80.mp4#t=1,3" at="2" speed="2" style="left:10px;width:100px" overrides='[{"fade":[0.5,1],"volume":[[1,1],[2,0.5,"ease-in"]]},{"at":".x","text":"hi"}]' data-name="甲"></video></section>
<section hidden><track kind="captions" src="c.vtt" srclang="zh"></section>
<section muted><audio src="b.mp3#t=0,5" volume="0.5"></audio><img src="p.png#t=0,2"></section>
</body></html>"#;

    #[test]
    fn 读舞台轨道片段() {
        let f = parse_film(DOC);
        assert_eq!(f.stage, (1080, 1920));
        assert_eq!(f.tracks.len(), 3);
        let c = &f.tracks[0].clips[0];
        assert_eq!((c.src.as_str(), c.t_in, c.t_out, c.at, c.speed), ("assets/一.mp4", 1.0, Some(3.0), 2.0, 2.0));
        assert_eq!(c.own.fade, Some((0.5, 1.0)));
        assert_eq!(c.own.volume.len(), 2);
        assert_eq!(c.own.volume[1].ease.as_deref(), Some("ease-in"));
        assert_eq!(c.page_overrides.len(), 1);
        assert_eq!(c.attrs["data-name"], "甲");
        assert!(f.tracks[1].hidden && f.tracks[1].captions.is_some());
        assert!(f.tracks[2].muted);
        assert_eq!(f.tracks[2].clips[0].volume, 0.5);
        assert!(f.problems.is_empty(), "{:?}", f.problems);
        let (st, _) = computed_style(&f, c);
        assert_eq!(css::last(&st, "opacity"), Some(".5"));
        assert_eq!(css::last(&st, "left"), Some("10px"));
    }
}
