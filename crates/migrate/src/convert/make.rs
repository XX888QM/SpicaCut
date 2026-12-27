
use super::{lexical, real_dir, Bucket, Cx};
use crate::film::{self, ClipKind, FilmClip};
use crate::report::Level;
use scraper::{ElementRef, Html, Selector};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use yunxin_core::model::*;
use yunxin_core::time::secs;
use yunxin_templates::make::{self as mk, Cue, Look, MakeInput, MakeMedia};
use yunxin_templates::source::MakeParams;

pub(super) type Key = (usize, usize);

struct Page<'a> {
    key: Key,
    fc: &'a FilmClip,
    label: String,
    kind: String,
    at: f64,
    len: f64,
    vars: BTreeMap<String, String>,
    texts: Vec<(String, String)>,
    imgs: Vec<(String, String)>,
    hole: bool,
    v: Value,
    retimed: Option<(String, String)>,
    edits: BTreeMap<String, String>,
    colors: BTreeMap<String, String>,
    subs: bool,
}

impl Page<'_> {
    fn text(&self, cls: &str) -> String {
        self.texts.iter().find(|t| t.0 == cls).map(|t| t.1.clone()).unwrap_or_default()
    }
    fn img(&self, cls: &str) -> Option<&str> {
        self.imgs.iter().find(|i| i.0 == cls).map(|i| i.1.as_str())
    }
}

const SETS: [(&str, &str); 4] = [("talk", "口播包装"), ("product", "产品介绍"), ("car", "车辆介绍"), ("promo", "活动促销")];
const COLORS: [(&str, &str); 9] = [("bg", "底色"), ("ink", "文字颜色"), ("acc", "主色"), ("on", "主色上的字"), ("card", "卡片颜色"), ("ci", "卡片字色"), ("plate", "招牌底色"), ("ptxt", "招牌字色"), ("road", "路面")];

fn num(x: f64) -> String {
    let t = format!("{:.2}", x);
    let t = t.trim_end_matches('0').trim_end_matches('.');
    t.to_string()
}

fn sha6(s: &str) -> String {
    sha1_smol::Sha1::from(s).digest().to_string()[..6].to_string()
}

fn untouched(html: &str, hash: &str, kind: &str) -> Result<Option<(String, String)>, String> {
    if sha6(html) == hash {
        return Ok(None);
    }
    let bad = || Err("网页文件改过（跟一键做出来的不一样）".to_string());
    if kind != "talkBar" {
        return bad();
    }
    let (Some((v_at, v_raw)), Some(total)) = (script_v(html), root_var(html, "--clip-length")) else { return bad() };
    let Ok(Value::Object(mut v)) = serde_json::from_str::<Value>(v_raw) else { return bad() };
    let Some(Value::Array(segs)) = v.get_mut("segs") else { return bad() };
    let Some(Value::Array(last)) = segs.last_mut() else { return bad() };
    let (Some(end), Ok(orig)) = (last.get(1).cloned(), serde_json::from_str::<Value>(total.trim_end_matches('s'))) else { return bad() };
    if last.len() != 2 || end == orig {
        return bad();
    }
    last[1] = orig.clone();
    let mut fixed = html.to_string();
    fixed.replace_range(v_at..v_at + v_raw.len(), &serde_json::to_string(&v).unwrap_or_default());
    if sha6(&fixed) == hash {
        Ok(Some((orig.to_string(), end.to_string())))
    } else {
        bad()
    }
}

fn script_v(html: &str) -> Option<(usize, &str)> {
    let at = html.find("\nconst V = ")? + "\nconst V = ".len();
    let end = html[at..].find(";\n")?;
    Some((at, &html[at..at + end]))
}

fn root_var<'a>(html: &'a str, name: &str) -> Option<&'a str> {
    let at = html.find(":root{")? + 6;
    let body = &html[at..at + html[at..].find('}')?];
    body.split(';').find_map(|d| d.split_once(':').filter(|(k, _)| k.trim() == name).map(|(_, v)| v.trim()))
}

fn root_vars(html: &str) -> BTreeMap<String, String> {
    let Some(at) = html.find(":root{").map(|i| i + 6) else { return BTreeMap::new() };
    let Some(end) = html[at..].find('}') else { return BTreeMap::new() };
    html[at..at + end].split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
}

fn first_class(e: ElementRef) -> String {
    e.value().attr("class").and_then(|c| c.split_whitespace().next()).unwrap_or_default().to_string()
}

fn text_of(e: ElementRef) -> String {
    let mut s = String::new();
    for n in e.descendants() {
        match n.value() {
            scraper::Node::Text(t) => s.push_str(t),
            scraper::Node::Element(x) if x.name() == "br" => s.push('\n'),
            _ => {}
        }
    }
    s
}

impl Cx<'_> {
    pub(super) fn make_pages(&mut self) -> HashMap<Key, Vec<(Bucket, Clip)>> {
        let mut groups: BTreeMap<String, Vec<(Key, &FilmClip)>> = BTreeMap::new();
        for (fi, t) in self.film.tracks.iter().enumerate() {
            for (ci, c) in t.clips.iter().enumerate() {
                if let Some(m) = c.attrs.get("data-yx-make").filter(|_| matches!(c.kind, ClipKind::Page | ClipKind::Video)) {
                    groups.entry(m.clone()).or_default().push(((fi, ci), c));
                }
            }
        }
        let mut out = HashMap::new();
        for (mark, members) in groups {
            let set = mark.split(':').next().unwrap_or_default().to_string();
            if !SETS.iter().any(|s| s.0 == set) || !members.iter().any(|m| m.1.kind == ClipKind::Page) {
                continue;
            }
            self.make_group(&set, members, &mut out);
        }
        out
    }

    fn read_page<'f>(&mut self, key: Key, fc: &'f FilmClip) -> Result<Page<'f>, String> {
        let file = self.opts.draft_dir.join(&fc.src);
        let html = std::fs::read_to_string(&file).map_err(|_| "网页文件找不到".to_string())?;
        let stem = Path::new(&fc.src).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (label, hash) = stem.rsplit_once('-').filter(|(_, h)| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("不是一键做出来的镜头页（文件名里没有指纹）")?;
        let doc = Html::parse_document(&html);
        let sel = |s: &str| Selector::parse(s).expect("常量选择器");
        let kind = doc.select(&sel("title")).next().map(|t| t.text().collect::<String>()).unwrap_or_default();
        let retimed = untouched(&html, hash, &kind)?;
        let (style, _) = film::computed_style(self.film, fc);
        if !style.is_empty() || !fc.classes.is_empty() || fc.reverse || fc.disabled {
            return Err("片段上加过位置、样式或者停用了".into());
        }
        if let Some(a) = fc.attrs.keys().find(|k| !matches!(k.as_str(), "data-props" | "data-yx-make" | "data-name")) {
            return Err(format!("片段上有新版带不过来的设置（{a}）"));
        }
        let mut texts = Vec::new();
        for e in doc.select(&sel("[data-fit]")) {
            texts.push((first_class(e), text_of(e)));
        }
        let dir = Path::new(&fc.src).parent().unwrap_or(Path::new(""));
        let imgs = doc
            .select(&sel("img"))
            .filter_map(|e| {
                let cls = first_class(e);
                let src = e.value().attr("src")?;
                let rel = lexical(&dir.join(film::pct_decode(src.split('#').next().unwrap_or(src)))).to_string_lossy().into_owned();
                Some((cls, rel))
            })
            .collect();
        let hole = doc.select(&sel(".hole")).next().is_some();
        let v = script_v(&html).and_then(|(_, raw)| serde_json::from_str(raw).ok()).unwrap_or(Value::Null);
        let (mut edits, mut colors, mut subs) = (BTreeMap::new(), BTreeMap::new(), false);
        for o in &fc.page_overrides {
            let at = o["at"].as_str().unwrap_or_default();
            let keys: Vec<&str> = o.as_object().map(|m| m.keys().map(String::as_str).collect()).unwrap_or_default();
            if at == ":root" && keys.iter().all(|k| *k == "at" || *k == "style") {
                for (k, val) in o["style"].as_object().into_iter().flatten() {
                    let val = val.as_str().map(str::to_string).unwrap_or_else(|| val.to_string());
                    match k.as_str() {
                        "--clip-length" => {}
                        "--subs" => subs = val.trim() == "1",
                        c if COLORS.iter().any(|x| format!("--{}", x.0) == c) => {
                            colors.insert(c.to_string(), val);
                        }
                        other => return Err(format!("改过页面的 {other}")),
                    }
                }
            } else if let (Some(cls), true, Some(t)) = (at.strip_prefix('.'), keys.iter().all(|k| *k == "at" || *k == "text"), o["text"].as_str()) {
                if !texts.iter().any(|x: &(String, String)| x.0 == cls) {
                    return Err(format!("改过页面里的 {at}"));
                }
                edits.insert(cls.to_string(), t.to_string());
            } else {
                return Err(format!("改过页面里 {at} 的样子（不只是改字）"));
            }
        }
        let speed = if fc.speed > 0.0 { fc.speed } else { 1.0 };
        let len = (fc.t_out.unwrap_or(fc.t_in) - fc.t_in) / speed;
        Ok(Page { key, fc, label: label.to_string(), kind, at: fc.at, len, vars: root_vars(&html), texts, imgs, hole, v, retimed, edits, colors, subs })
    }

    fn make_media(&mut self, rel: &str, video: bool) -> MakeMedia {
        let info = self.media(rel);
        if !self.opts.draft_dir.join(rel).exists() {
            self.rep.add(Level::说明, "", format!("一键成片用的素材 {rel} 在草稿文件夹里找不到，路径照搬，导出前要补上"));
        }
        let dir = real_dir(&self.opts.draft_dir);
        let (w, h) = info.and_then(|m| m.size).unwrap_or((0.0, 0.0));
        MakeMedia { path: lexical(&dir.join(rel)).display().to_string(), video, secs: if video { info.and_then(|m| m.duration).unwrap_or(0.0) } else { 0.0 }, width: w as u32, height: h as u32 }
    }

    fn page_media(&mut self, p: &Page, cls: &str, videos: &[(Key, &FilmClip)], used: &mut Vec<Key>) -> Option<MakeMedia> {
        if let Some(rel) = p.img(cls).map(str::to_string) {
            return Some(self.make_media(&rel, false));
        }
        if p.hole {
            let (k, v) = videos.iter().find(|(_, v)| (v.at - p.at).abs() < 0.002)?;
            used.push(*k);
            let src = v.src.clone();
            return Some(self.make_media(&src, true));
        }
        None
    }

    fn make_group(&mut self, set: &str, members: Vec<(Key, &FilmClip)>, out: &mut HashMap<Key, Vec<(Bucket, Clip)>>) {
        let name = SETS.iter().find(|s| s.0 == set).map_or("", |s| s.1);
        let videos: Vec<(Key, &FilmClip)> = members.iter().filter(|m| m.1.kind == ClipKind::Video).copied().collect();
        let mut pages = Vec::new();
        let mut bad = Vec::new();
        for (key, fc) in members.iter().filter(|m| m.1.kind == ClipKind::Page) {
            match self.read_page(*key, fc) {
                Ok(p) => pages.push(p),
                Err(why) => bad.push((fc.id.clone(), why)),
            }
        }
        let lost = |cx: &mut Self, why: String| cx.rep.add(Level::丢失, "", format!("{name}没带过来：{why}，新版照不出原来的样子"));
        for (id, why) in &bad {
            lost(self, format!("『{id}』{why}"));
        }
        if pages.is_empty() || (set != "talk" && !bad.is_empty()) {
            return;
        }
        pages.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.label.cmp(&b.label)));
        let acc = pages[0].vars.get("--acc").cloned().unwrap_or_default();
        let Some(theme) = mk::sets().into_iter().find(|s| s.id == set).and_then(|s| s.themes.into_iter().find(|t| mk::theme_color(set, t.0).is_some_and(|c| c.eq_ignore_ascii_case(&acc)))) else {
            return lost(self, format!("配色（主色 {acc}）不是一键成片的配色"));
        };
        let stage = self.film.stage;
        let wide = stage.0 > stage.1;
        let captions = set != "talk" && pages.iter().any(|p| p.subs);
        let mut used = Vec::new();
        let input = match set {
            "talk" => self.talk_input(&pages),
            "promo" => Ok(self.promo_input(&pages, &videos, &mut used)),
            _ => Ok(self.car_input(&pages, &videos, &mut used, set == "product")),
        };
        let input = match input {
            Ok(i) => i,
            Err(why) => return lost(self, why),
        };
        let look = Look { wide, captions };
        let checked = (|| {
            let plan = mk::debug_plan(set, &input)?;
            let made = mk::make_with(set, theme.0, &input, look)?;
            Ok::<_, String>((plan, made))
        })();
        let (plan, made) = match checked {
            Ok(x) => x,
            Err(e) => return lost(self, format!("按原来填的内容重排不出来（{e}）")),
        };
        let pair = match pair_up(set, &pages, &plan) {
            Ok(x) => x,
            Err(why) => return lost(self, why),
        };
        if let Some(why) = self.compare(&pages, &pair, &plan, &made, theme.0) {
            return lost(self, why);
        }
        let from = pages[0].at;
        let speed = pages[0].fc.speed.clamp(0.1, 100.0);
        let k = if set == "talk" { 1.0 } else { 1.0 / speed };
        let mut notes = Vec::new();
        if set != "talk" && pages.iter().any(|p| (p.fc.speed - speed).abs() > 1e-3) {
            notes.push("各页放慢得不一样，新版整条按第一页的快慢放".to_string());
        }
        let total = made.template.beats;
        let last = plan.len() - 1;
        for (i, shot) in plan.iter().enumerate() {
            let p = &pages[pair[i]];
            let (want_at, want_len) = if set == "talk" { (shot["at"].as_f64().unwrap_or(0.0), shot["length"].as_f64().unwrap_or(0.0)) } else { (from + shot["at"].as_f64().unwrap_or(0.0) * k, shot["length"].as_f64().unwrap_or(0.0) * k) };
            let late = set != "talk" && i == last && p.len > want_len;
            if (p.at - want_at).abs() > 0.003 || (!late && (p.len - want_len).abs() > 0.003) || p.fc.t_in.abs() > 0.001 {
                notes.push(format!("『{}』原来第 {} 秒起、长 {} 秒，新版第 {} 秒起、长 {} 秒（新版按{}自动排）", p.label, num(p.at), num(p.len), num(want_at), num(want_len), if set == "talk" { "重点词、章节的时间" } else { "镜头顺序" }));
            }
        }
        let mut texts = BTreeMap::new();
        let mut colors = Vec::new();
        for (i, &j) in pair.iter().enumerate() {
            let p = &pages[j];
            for (cls, t) in &p.edits {
                if *t != p.text(cls) {
                    texts.insert(format!("s{}.{cls}", i + 1), t.clone());
                }
            }
            for (var, val) in &p.colors {
                if p.vars.get(var).is_none_or(|v| !v.eq_ignore_ascii_case(val)) {
                    let what = COLORS.iter().find(|c| format!("--{}", c.0) == *var).map_or("颜色", |c| c.1);
                    colors.push(format!("{what} {val}"));
                }
            }
        }
        let mut params = json!({ "make": MakeParams { set: set.into(), theme: theme.0.into(), input: input.clone() } });
        if captions {
            params["captions"] = json!(true);
        }
        if wide {
            params["wide"] = json!(true);
        }
        if !texts.is_empty() {
            params["fill"] = json!({ "texts": texts });
            let tpl = format!("make:{set}");
            if let Err(e) = yunxin_templates::source::resolve(&tpl, &params) {
                params.as_object_mut().map(|o| o.remove("fill"));
                self.rep.add(Level::丢失, "", format!("{name}里改过的字新版放不下（{e}），按原来的字画"));
            }
        }
        let len = secs(total);
        let source = Source::Template { template: format!("make:{set}"), params, duration: Some(len) };
        let mut clip = Clip::new(self.id("c"), source.clone(), secs(from), 0, len);
        clip.name = name.into();
        if (speed - 1.0).abs() > 1e-6 && set != "talk" {
            clip.speed = Speed::Constant(speed);
        }
        let bucket = || if set == "talk" { Bucket::Text } else { Bucket::Video };
        let mut clips = vec![(bucket(), clip.clone())];
        if set != "talk" {
            let end = clip.start + (len as f64 / speed).round() as i64;
            let p = &pages[pair[last]];
            let more = secs(p.at + p.len) - end;
            if more > 20_000 {
                let hold = (more / 10).clamp(500_000, 1_500_000).min(len);
                let mut x = Clip::new(self.id("c"), source, end, len - hold, len);
                x.speed = Speed::Constant((hold as f64 / more as f64).max(0.1));
                x.name = format!("{name}（结尾多停）");
                clips.push((bucket(), x));
                notes.push(format!("最后一页多停 {} 秒，照样带过来了", num(more as f64 / 1e6)));
            }
            if (speed - 1.0).abs() > 1e-6 {
                self.rep.add(Level::说明, "", format!("{name}跟着配音放慢到 {} 倍，照样带过来了", num(speed)));
            }
        }
        let host = pages.iter().map(|p| p.key).min_by_key(|k| (std::cmp::Reverse(k.0), k.1)).expect("至少一页");
        out.insert(host, clips);
        let under = videos.iter().filter(|(_, v)| pages.iter().any(|p| p.hole && (v.at - p.at).abs() < 0.002)).map(|x| x.0);
        for k in pages.iter().map(|p| p.key).chain(used).chain(under) {
            out.entry(k).or_default();
        }
        let shown: Vec<String> = if set == "talk" { talk_parts(&pages) } else { vec![format!("{} 个镜头：{}", plan.len(), plan.iter().map(|s| s["label"].as_str().unwrap_or_default().split_once('-').map_or("", |x| x.1).to_string()).collect::<Vec<_>>().join("、"))] };
        self.rep.add(Level::近似, "", format!("{name}带过来了（{}），样子按新版的画，跟原来略有不同", shown.join("、")));
        if let Some((a, b)) = pages.iter().find_map(|p| p.retimed.clone()) {
            self.rep.add(Level::近似, "", format!("{name}的进度条在现版里改过结束时间（{a} 秒改成 {b} 秒，剪短以后改的），新版按视频长度自动走满"));
        }
        for n in notes {
            self.rep.add(Level::近似, "", format!("{name}{n}"));
        }
        if !colors.is_empty() {
            self.rep.add(Level::丢失, "", format!("{name}改过的颜色没带过来（{}），按原配色『{}』画", colors.join("、"), theme.1));
        }
    }

    fn compare(&self, pages: &[Page], pair: &[usize], plan: &[Value], made: &mk::Made, theme: &str) -> Option<String> {
        let colors = &made.template.themes[0].vars;
        for (i, shot) in plan.iter().enumerate() {
            let p = &pages[pair[i]];
            let label = p.label.as_str();
            if shot["kind"] != p.kind.as_str() {
                return Some(format!("『{label}』不是这一套的镜头页"));
            }
            for (k, _) in COLORS {
                let (old, new) = (p.vars.get(&format!("--{k}")), colors.get(k));
                if old.is_none_or(|o| new.is_none_or(|n| !o.eq_ignore_ascii_case(n))) {
                    return Some(format!("『{label}』的配色不是一键成片的『{theme}』"));
                }
            }
            let pre = format!("s{}.", i + 1);
            let mut want: Vec<(String, String)> = made.template.fields.iter().filter_map(|f| f.id.strip_prefix(&pre).map(|c| (c.to_string(), f.default.clone()))).collect();
            let mut got = p.texts.clone();
            want.sort();
            got.sort();
            if want != got {
                return Some(format!("『{label}』的字跟原来填的对不上"));
            }
            let url = |x: &Value| x["url"].as_str().or_else(|| x.as_str()).map(|u| u.trim_start_matches("file://").to_string());
            let v = &shot["v"];
            let mine: Vec<String> = ["media", "prev", "still", "logo"].iter().filter_map(|k| url(&v[*k])).chain(v["shots"].as_array().into_iter().flatten().filter_map(url)).collect();
            let abs = |rel: &str| {
                let dir = real_dir(&self.opts.draft_dir);
                lexical(&dir.join(rel)).display().to_string()
            };
            let pairs = [("ph", url(&v["media"])), ("phprev", url(&v["prev"])), ("logo", url(&v["logo"]))];
            for (cls, want) in pairs {
                if let Some(rel) = p.img(cls) {
                    if want.as_deref() != Some(abs(rel).as_str()) {
                        return Some(format!("『{label}』的照片跟原来填的对不上"));
                    }
                }
            }
            for (j, s) in v["shots"].as_array().into_iter().flatten().enumerate() {
                if p.img(&format!("ph{}", j + 1)).map(abs) != url(s) {
                    return Some(format!("『{label}』的照片跟原来填的对不上"));
                }
            }
            if p.imgs.iter().any(|(_, rel)| !mine.contains(&abs(rel))) {
                return Some(format!("『{label}』的照片跟原来填的对不上"));
            }
            if (p.hole && v["media"]["video"] != true) || (!p.hole && v["media"]["video"] == true && matches!(p.kind.as_str(), "carOpen" | "carShot")) {
                return Some(format!("『{label}』的视频框跟原来填的对不上"));
            }
        }
        None
    }

    fn talk_input(&mut self, pages: &[Page]) -> Result<MakeInput, String> {
        let mut i = MakeInput::default();
        let mut put = |k: &str, v: String| {
            if !v.is_empty() {
                i.texts.insert(k.into(), v);
            }
        };
        let bar = pages.iter().find(|p| p.kind == "talkBar");
        for p in pages {
            match p.kind.as_str() {
                "talkTitle" => {
                    put("title", p.text("t1"));
                    put("sub", p.text("t2"));
                }
                "talkName" => {
                    put("person", p.text("pn"));
                    put("role", p.text("pr"));
                }
                "end" => {
                    put("brand", p.text("brand2"));
                    put("phone", p.text("phone"));
                    put("address", p.text("addr"));
                    put("closing", p.text("closing"));
                }
                _ => {}
            }
        }
        for p in pages.iter().filter(|p| p.kind == "talkKey") {
            i.keywords.push(Cue { at: p.at, text: p.text("kw"), sub: p.text("ks") });
        }
        if let Some(end) = pages.iter().find(|p| p.kind == "end") {
            if let Some(rel) = end.img("logo").map(str::to_string) {
                i.logo = Some(self.make_media(&rel, false));
            }
            i.tail = Some(end.at);
        } else {
            i.end = Some(false);
        }
        match bar {
            Some(b) => {
                (i.from, i.to) = (b.at, b.at + b.len);
                let segs = b.v["segs"].as_array().ok_or("进度条页里没有分段")?;
                for (n, s) in segs.iter().enumerate() {
                    let name = b.text(&format!("c{}", n + 1));
                    if !name.is_empty() {
                        i.chapters.push(Cue { at: b.at + s[0].as_f64().unwrap_or(0.0), text: name, sub: String::new() });
                    }
                }
            }
            None => {
                i.bar = Some(false);
                let (from, to) = self.video_span().ok_or("片子里找不到口播视频，算不出口播从哪到哪")?;
                (i.from, i.to) = (from, to);
            }
        }
        Ok(i)
    }

    fn video_span(&mut self) -> Option<(f64, f64)> {
        let mut span: Option<(f64, f64)> = None;
        let clips: Vec<FilmClip> = self.film.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Video && !c.disabled && !c.attrs.contains_key("data-yx-make")).cloned().collect();
        for c in clips {
            let out = c.t_out.or_else(|| self.media(&c.src).and_then(|m| m.duration))?;
            let (a, b) = (c.at, c.at + (out - c.t_in) / c.speed.max(0.01));
            span = Some(span.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        }
        span
    }

    fn car_input(&mut self, pages: &[Page], videos: &[(Key, &FilmClip)], used: &mut Vec<Key>, goods: bool) -> MakeInput {
        let mut i = MakeInput::default();
        let put = |i: &mut MakeInput, k: &str, v: String| {
            if !v.is_empty() {
                i.texts.insert(k.into(), v);
            }
        };
        let of = |kind: &'static str| pages.iter().filter(move |p| p.kind == kind);
        if let Some(open) = of("carOpen").next() {
            put(&mut i, "name", open.text("name"));
            put(&mut i, if goods { "shop" } else { "brand" }, open.text("brand"));
            put(&mut i, if goods { "tagline" } else { "slogan" }, open.text("slogan"));
            if let Some(m) = self.page_media(open, "ph", videos, used) {
                i.photos.push(m);
            }
        }
        let mut shots: Vec<&Page> = of("carShot").collect();
        shots.sort_by_key(|p| p.label.rsplit(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0));
        for p in shots {
            if let Some(m) = self.page_media(p, "ph", videos, used) {
                i.photos.push(m);
            }
            if p.texts.iter().any(|t| t.0 == "name") {
                let (pt, desc) = (p.text("point"), p.text("desc"));
                i.points.push(if desc.is_empty() { pt } else { format!("{pt}|{desc}") });
            }
        }
        for p in of("carList") {
            let mut rows: Vec<(u32, String)> = p.texts.iter().filter_map(|(c, t)| c.strip_prefix('x').and_then(|n| n.parse().ok()).map(|n| (n, t.clone()))).collect();
            rows.sort();
            i.points.extend(rows.into_iter().map(|r| r.1));
        }
        if let Some(p) = of("carPrice").next() {
            put(&mut i, "price", if goods { format!("{}{}", p.text("price"), p.text("unit")) } else { p.text("price") });
            put(&mut i, if goods { "priceNote" } else { "note" }, p.text("note"));
        }
        if let Some(p) = of("end").next() {
            put(&mut i, if goods { "shop" } else { "brand" }, p.text("brand2"));
            put(&mut i, "phone", p.text("phone"));
            put(&mut i, "address", p.text("addr"));
            if goods {
                put(&mut i, "cta", p.text("cta"));
            } else {
                put(&mut i, "closing", p.text("closing"));
            }
            if let Some(rel) = p.img("logo").map(str::to_string) {
                i.logo = Some(self.make_media(&rel, false));
            }
        }
        i
    }

    fn promo_input(&mut self, pages: &[Page], videos: &[(Key, &FilmClip)], used: &mut Vec<Key>) -> MakeInput {
        let mut i = MakeInput::default();
        let put = |i: &mut MakeInput, k: &str, v: String| {
            if !v.is_empty() {
                i.texts.insert(k.into(), v);
            }
        };
        let of = |kind: &str| pages.iter().find(|p| p.kind == kind);
        let mut photos: Vec<MakeMedia> = Vec::new();
        let mut add = |m: Option<MakeMedia>| {
            if let Some(m) = m.filter(|m| !photos.iter().any(|x| x.path == m.path)) {
                photos.push(m);
            }
        };
        if let Some(p) = of("promoOpen") {
            put(&mut i, "title", p.text("tt"));
            put(&mut i, "brand", p.text("brand"));
            add(self.page_media(p, "ph", videos, used));
        }
        if let Some(p) = of("promoPrice") {
            put(&mut i, "was", p.text("wn"));
            put(&mut i, "now", p.text("price"));
            add(self.page_media(p, "ph", videos, used));
        }
        if let Some(p) = of("promoOffer") {
            let mut rows: Vec<(u32, String)> = p.texts.iter().filter_map(|(c, t)| c.strip_prefix('x').and_then(|n| n.parse().ok()).map(|n| (n, t.clone()))).collect();
            rows.sort();
            i.offers = rows.into_iter().map(|r| r.1).collect();
            add(self.page_media(p, "ph", videos, used));
            let mut pile: Vec<(u32, String)> = p.imgs.iter().filter_map(|(c, rel)| c.strip_prefix("ph").and_then(|n| n.parse().ok()).map(|n| (n, rel.clone()))).collect();
            pile.sort();
            for (_, rel) in pile {
                add(Some(self.make_media(&rel, false)));
            }
        }
        i.photos = photos;
        if let Some(p) = of("promoEnd") {
            put(&mut i, "deadline", p.text("dd"));
            put(&mut i, "button", p.text("bt"));
            put(&mut i, "brand", p.text("brand2"));
            put(&mut i, "phone", p.text("phone"));
            put(&mut i, "address", p.text("addr"));
            put(&mut i, "title", p.text("ttl"));
        }
        i
    }
}

fn pair_up(set: &str, pages: &[Page], plan: &[Value]) -> Result<Vec<usize>, String> {
    let mut used = vec![false; pages.len()];
    let mut out = Vec::new();
    for (i, shot) in plan.iter().enumerate() {
        let (kind, label) = (shot["kind"].as_str().unwrap_or_default(), shot["label"].as_str().unwrap_or_default());
        let hit = if set == "talk" {
            let n = plan[..i].iter().filter(|s| s["kind"] == kind).count();
            pages.iter().enumerate().filter(|(_, p)| p.kind == kind).nth(n).map(|x| x.0)
        } else {
            pages.iter().position(|p| p.label == label)
        };
        let Some(j) = hit.filter(|j| !used[*j]) else {
            return Err(format!("按原来填的内容会有『{label}』，草稿里没有这一页"));
        };
        used[j] = true;
        out.push(j);
    }
    match used.iter().position(|u| !u) {
        Some(j) => Err(format!("『{}』按原来填的内容排不出这一页", pages[j].label)),
        None => Ok(out),
    }
}

fn talk_parts(pages: &[Page]) -> Vec<String> {
    let has = |k: &str| pages.iter().any(|p| p.kind == k);
    let keys = pages.iter().filter(|p| p.kind == "talkKey").count();
    let mut v = Vec::new();
    if has("talkTitle") {
        v.push("标题".to_string());
    }
    if has("talkName") {
        v.push("人名条".into());
    }
    if keys > 0 {
        v.push(format!("重点 {keys} 条"));
    }
    if has("talkBar") {
        v.push("进度条".into());
    }
    if has("end") {
        v.push("关注页".into());
    }
    v
}
