
mod kit;
mod motion;
mod pages;
pub mod web;

use crate::instance::MediaIn;
use crate::model::{Body, Clip, Field, Fit, Music, Node, Size, Slot, Template, Theme};
use pages::{H, M, V};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SetInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub themes: Vec<(&'static str, &'static str)>,
    pub fields: Vec<[&'static str; 4]>,
}

const NAMES: [(&str, &str); 4] = [("product", "产品介绍"), ("car", "车辆介绍"), ("promo", "活动促销"), ("talk", "口播包装")];

const THEMES: [(&str, &str, &str, &str); 13] = [
    ("product", "warm", "暖白金", "#f3ede1 #1a1510 #b9822b #ffffff #ffffff #1a1510 #1a1510 #fbf3e2 #1a1510"),
    ("product", "blue", "清爽蓝", "#e9f0f8 #0a1a2f #0f5fe0 #ffffff #ffffff #0a1a2f #0a2a5e #ffffff #0a2a5e"),
    ("product", "black", "黑金", "#17130e #f8f0e0 #e2ae55 #1a1408 #272018 #f8f0e0 #17130e #f0c878 #17130e"),
    ("product", "fun", "活力橙", "#fff0d9 #45180a #ff5a36 #ffffff #ffffff #45180a #ffc928 #4a1500 #ffc928"),
    ("car", "warm", "暖白金", "#f3ede1 #1a1510 #b9822b #ffffff #ffffff #1a1510 #1a1510 #fbf3e2 #221c16"),
    ("car", "blue", "清爽蓝", "#e9f0f8 #0a1a2f #0f5fe0 #ffffff #ffffff #0a1a2f #0f4fc4 #ffffff #16243a"),
    ("car", "black", "黑金", "#17130e #f8f0e0 #e2ae55 #1a1408 #272018 #f8f0e0 #17130e #f0c878 #060504"),
    ("promo", "red", "大红", "#d62a1b #fff6e6 #ffd247 #7a0d00 #fff4df #5a0e05 #fff4df #c81e10 #5a0e05"),
    ("promo", "orange", "暖橙", "#ffefd8 #3b1600 #f2600c #ffffff #ffffff #3b1600 #f2600c #ffffff #3b1600"),
    ("promo", "green", "春绿", "#e6f5ea #0b2c1a #0c8a4b #ffffff #ffffff #0b2c1a #0c8a4b #ffffff #0b2c1a"),
    ("talk", "yellow", "黄黑", "#fff3c4 #17140a #ffd21f #17140a #ffffff #17140a #17140a #ffffff #17140a"),
    ("talk", "blue", "蓝白", "#e9f0f8 #0a1a2f #1768ff #ffffff #ffffff #0a1a2f #ffffff #0a1a2f #16243a"),
    ("talk", "gold", "暖金", "#f3ede1 #1a1510 #c08a35 #ffffff #fffaf0 #1a1510 #fffaf0 #1a1510 #221c16"),
];
const VARS: [&str; 9] = ["bg", "ink", "acc", "on", "card", "ci", "plate", "ptxt", "road"];

fn fields_of(set: &str) -> Vec<[&'static str; 4]> {
    let company: [[&str; 4]; 3] = [["brand", "店名", "text", "不填就不显示"], ["phone", "电话", "text", "不填就不显示"], ["logo", "头像", "photo", "结尾的头像，不选就用店名第一个字"]];
    match set {
        "product" => vec![
            ["name", "产品名", "text", "必填，例：手工桂花糕"],
            ["tagline", "一句话介绍", "text", "可不填"],
            ["photos", "照片/视频", "photos", "第一张做开场；不选也能出"],
            ["points", "卖点", "lines", "一行一条；想加小字说明就写“卖点|说明”"],
            ["price", "价格", "text", "例：39.9元、398元/天；不填就没有价格页"],
            ["priceNote", "价格说明", "text", "可不填"],
            ["cta", "行动按钮", "text", "例：点下方链接；可不填"],
            ["shop", "店名", "text", "不填就不显示"],
            ["phone", "电话", "text", "不填就不显示"],
            ["address", "地址", "text", "不填就不显示"],
            ["logo", "头像", "photo", "结尾的头像，不选就用店名第一个字"],
        ],
        "car" => {
            let mut v = vec![
                ["name", "车名", "text", "必填，例：奔驰 G500"],
                ["slogan", "一句话介绍", "text", "可不填"],
                ["photos", "照片/视频", "photos", "第一张做开场；不选也能出"],
                ["points", "卖点", "lines", "一行一条；想加小字说明就写“卖点|说明”"],
                ["price", "日租价", "text", "例：398；不填就没有价格页"],
                ["note", "价格说明", "text", "可不填"],
                ["closing", "结束语", "text", "可不填"],
                ["address", "地址", "text", "不填就不显示"],
            ];
            v.extend(company);
            v
        }
        "promo" => {
            let mut v = vec![
                ["title", "活动标题", "text", "必填"],
                ["photos", "照片/视频", "photos", "第一个做开场，最多用 4 个；不选也能出"],
                ["offers", "优惠内容", "lines", "一行一条，第一条会上开场"],
                ["was", "原价", "text", "可不填"],
                ["now", "现价", "text", "不填就没有价格页"],
                ["deadline", "截止日期", "text", "例：12月31日"],
                ["button", "按钮文字", "text", "例：马上预订"],
                ["address", "地址", "text", "不填就不显示"],
            ];
            v.extend_from_slice(&company[..2]);
            v
        }
        _ => {
            let mut v = vec![
                ["title", "开头大标题", "text", "不填就不加"],
                ["sub", "副标题", "text", "可不填"],
                ["person", "姓名", "text", "不填就没有人名条"],
                ["role", "身份", "text", "可不填"],
                ["keywords", "重点词", "times", "一行一个：时间 重点词|小字，例：0:12 押金全退"],
                ["chapters", "章节", "times", "一行一个：时间 章节名；不填就是一整条进度条"],
                ["closing", "结束语", "text", "可不填"],
            ];
            v.extend(company);
            v
        }
    }
}

pub fn theme_color(set: &str, theme: &str) -> Option<String> {
    THEMES.iter().find(|t| t.0 == set && t.1 == theme).and_then(|t| t.3.split(' ').nth(2)).map(String::from)
}

pub fn sets() -> Vec<SetInfo> {
    NAMES
        .iter()
        .map(|(id, name)| SetInfo { id, name, themes: THEMES.iter().filter(|t| t.0 == *id).map(|t| (t.1, t.2)).collect(), fields: fields_of(id) })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MakeMedia {
    pub path: String,
    pub video: bool,
    pub secs: f64,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cue {
    pub at: f64,
    pub text: String,
    pub sub: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MakeInput {
    pub texts: BTreeMap<String, String>,
    pub photos: Vec<MakeMedia>,
    pub logo: Option<MakeMedia>,
    pub points: Vec<String>,
    pub offers: Vec<String>,
    pub keywords: Vec<Cue>,
    pub chapters: Vec<Cue>,
    pub from: f64,
    pub to: f64,
    pub tail: Option<f64>,
    pub bar: Option<bool>,
    pub end: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Made {
    pub template: Template,
    pub media: Vec<MediaIn>,
    pub start: f64,
    pub shots: Vec<String>,
    pub missing: Vec<String>,
}

struct Shot {
    kind: &'static str,
    label: String,
    length: f64,
    v: V,
}

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn split(s: &str) -> (String, String) {
    let mut it = s.split(['|', '｜']);
    let a = it.next().unwrap_or("").trim().to_string();
    let b = it.collect::<Vec<_>>().join(" ").trim().to_string();
    (a, b)
}

pub fn price_of(text: &str) -> (String, String) {
    let t = text.trim();
    let mut end = 0;
    let mut i = 0;
    let b: Vec<(usize, char)> = t.char_indices().collect();
    if let Some((_, c)) = b.first() {
        if *c == '¥' || *c == '￥' {
            i = 1;
            while i < b.len() && b[i].1.is_whitespace() {
                i += 1;
            }
        }
    }
    let num = |i: &mut usize| -> bool {
        if *i < b.len() && b[*i].1.is_ascii_digit() {
            while *i < b.len() && (b[*i].1.is_ascii_digit() || b[*i].1 == '.' || b[*i].1 == ',') {
                *i += 1;
            }
            true
        } else {
            false
        }
    };
    if !num(&mut i) {
        return (t.to_string(), String::new());
    }
    end = end.max(i);
    let mut j = i;
    while j < b.len() && b[j].1.is_whitespace() {
        j += 1;
    }
    if j < b.len() && "-~～–—至到".contains(b[j].1) {
        let mut k = j + 1;
        while k < b.len() && b[k].1.is_whitespace() {
            k += 1;
        }
        if num(&mut k) {
            end = k;
        }
    }
    let at = b.get(end).map(|x| x.0).unwrap_or(t.len());
    (t[..at].to_string(), t[at..].trim().to_string())
}

fn stretch(shots: &mut [Shot], min: f64) {
    let total: f64 = shots.iter().map(|s| s.length).sum();
    let k = (min / total).clamp(1.0, 1.6);
    for s in shots {
        s.length = (s.length * k * 10.0).round() / 10.0;
    }
}

struct Ctx<'a> {
    input: &'a MakeInput,
    media: Vec<M>,
    logo: Option<M>,
}

impl Ctx<'_> {
    fn txt(&self, k: &str) -> String {
        self.input.texts.get(k).map(|s| s.trim().to_string()).unwrap_or_default()
    }
}

fn listed(v: &[String], most: usize) -> Vec<String> {
    v.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(most).collect()
}

fn car_shots(c: &Ctx, goods: bool) -> Result<Vec<Shot>, String> {
    let name = c.txt("name");
    if name.is_empty() {
        return Err(if goods { "还没填产品名" } else { "还没填车名" }.into());
    }
    let pre = if goods { "产品" } else { "车辆" };
    let (slogan, note, brand, closing) = if goods { (c.txt("tagline"), c.txt("priceNote"), c.txt("shop"), name.clone()) } else { (c.txt("slogan"), c.txt("note"), c.txt("brand"), c.txt("closing")) };
    let media: Vec<M> = c.media.iter().take(9).copied().collect();
    let points = listed(&c.input.points, 15);
    let still = media.iter().find(|m| !m.video).copied();
    let shown: Vec<M> = media.iter().skip(1).copied().collect();
    let rest: Vec<String> = points.iter().skip(shown.len()).cloned().collect();
    let price = c.txt("price");
    let (phone, address, cta) = (c.txt("phone"), c.txt("address"), c.txt("cta"));
    let mut ends = Vec::new();
    for (i, p) in rest.chunks(5).enumerate() {
        let k = p.len();
        let v = V { name: name.clone(), points: p.iter().map(|x| { let (a, b) = split(x); [a, b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("：") }).collect(), media: still.or(media.first().copied()), vv: 2 + i as i32, ..Default::default() };
        let _ = k;
        ends.push(Shot { kind: "carList", label: format!("{pre}-卖点{}", if i > 0 { i.to_string() } else { String::new() }), length: (1.9 + 0.95 * p.len() as f64).min(6.2), v });
    }
    if !price.is_empty() {
        let mut v = V { name: name.clone(), note: note.clone(), media: still, ..Default::default() };
        if goods {
            (v.price, v.price_unit) = price_of(&price);
        } else {
            v.price = price.clone();
            v.price_label = "日租".into();
            v.price_unit = if price.contains('元') || price.contains('天') { String::new() } else { "元/天".into() };
        }
        ends.push(Shot { kind: "carPrice", label: format!("{pre}-价格"), length: 3.6, v });
    }
    let has_logo = c.logo.is_some();
    let want_end = if goods { !brand.is_empty() || has_logo || !cta.is_empty() || !phone.is_empty() || !address.is_empty() } else { !brand.is_empty() || has_logo || !phone.is_empty() || !address.is_empty() || !closing.is_empty() };
    if want_end {
        let v = V {
            brand: brand.clone(),
            avatar: brand.chars().next().map(String::from).unwrap_or_default(),
            logo: c.logo,
            phone,
            address,
            closing: if !closing.is_empty() { closing } else if !brand.is_empty() || has_logo { String::new() } else { name.clone() },
            cta,
            still,
            ..Default::default()
        };
        ends.push(Shot { kind: "end", label: format!("{pre}-结尾"), length: 3.8, v });
    }
    let base = 3.0 + ends.iter().map(|s| s.length).sum::<f64>();
    let each = ((30.0 - base) / shown.len().max(1) as f64).clamp(1.8, 2.8);
    let mut shots = vec![Shot { kind: "carOpen", label: format!("{pre}-开场"), length: 3.0, v: V { brand: brand.clone(), name: name.clone(), slogan, media: media.first().copied(), vv: 0, ..Default::default() } }];
    for (i, m) in shown.iter().enumerate() {
        let (point, desc) = split(points.get(i).map(String::as_str).unwrap_or(""));
        let was = media[i];
        let card = !m.video && !was.video;
        if card {
            shots.last_mut().unwrap().v.leave = if i > 0 { "cut" } else { "morph" }.into();
        }
        shots.push(Shot {
            kind: "carShot",
            label: format!("{pre}-照片{}", i + 1),
            length: each,
            v: V {
                brand: brand.clone(),
                name: name.clone(),
                bare: point.is_empty(),
                point: if point.is_empty() { name.clone() } else { point },
                desc,
                n: shown.len(),
                first: i == 0,
                enter: if card { "cut" } else { "road" }.into(),
                prev: card.then_some(was),
                media: Some(*m),
                vv: i as i32 + 1,
                pv: i as i32,
                vi: i as i32,
                ..Default::default()
            },
        });
    }
    shots.extend(ends);
    stretch(&mut shots, 15.0);
    Ok(shots)
}

fn promo_shots(c: &Ctx) -> Result<Vec<Shot>, String> {
    let title = c.txt("title");
    if title.is_empty() {
        return Err("还没填活动标题".into());
    }
    let media: Vec<M> = c.media.iter().take(4).copied().collect();
    let first = media.first().copied();
    let second = media.get(1).copied().or(first);
    let stills: Vec<M> = media.iter().skip(1).chain(media.iter().take(1)).filter(|m| !m.video).copied().collect();
    let turn: Vec<M> = if stills.len() > 1 { stills } else if media.len() > 1 { second.into_iter().collect() } else { vec![] };
    let offers = listed(&c.input.offers, 5);
    let deadline = c.txt("deadline");
    let until = if deadline.is_empty() {
        String::new()
    } else if deadline.contains("截止") || deadline.ends_with('前') || deadline.contains("为止") {
        deadline.clone()
    } else {
        format!("{deadline}截止")
    };
    let mut shots = vec![Shot { kind: "promoOpen", label: "促销-开场".into(), length: 3.2, v: V { brand: c.txt("brand"), title: title.clone(), headline: offers.first().cloned().unwrap_or_default(), until: until.clone(), media: first, ..Default::default() } }];
    if !offers.is_empty() {
        let n = offers.len();
        shots.push(Shot {
            kind: "promoOffer",
            label: "促销-优惠".into(),
            length: (2.6 + 0.5 * n as f64).max(1.5 * turn.len() as f64),
            v: V { title: title.clone(), offers, media: if turn.len() == 1 { second } else { None }, shots: if turn.len() > 1 { turn.clone() } else { vec![] }, ..Default::default() },
        });
    }
    let now = c.txt("now");
    if !now.is_empty() {
        let unit = if now.contains(['元', '¥', '￥', '折']) { String::new() } else { "元".into() };
        shots.push(Shot { kind: "promoPrice", label: "促销-价格".into(), length: 3.8, v: V { was: c.txt("was"), now, was_label: "原价".into(), now_label: "现价".into(), price_unit: unit, until, media: second, ..Default::default() } });
    }
    shots.push(Shot {
        kind: "promoEnd",
        label: "促销-结尾".into(),
        length: 3.4,
        v: V { title, deadline: deadline.clone(), deadline_label: "活动截止".into(), button: c.txt("button"), brand: c.txt("brand"), phone: c.txt("phone"), address: c.txt("address"), ..Default::default() },
    });
    stretch(&mut shots, 10.0);
    Ok(shots)
}

fn talk_shots(c: &Ctx) -> Result<Vec<(Shot, f64)>, String> {
    let i = c.input;
    let (from, to) = (i.from, i.to);
    let length = r3(to - from);
    if length < 2.0 {
        return Err("这段视频太短了（不到 2 秒）".into());
    }
    let cues = |list: &[Cue], what: &str| -> Result<Vec<Cue>, String> {
        let mut v: Vec<Cue> = list.iter().map(|x| Cue { at: x.at, text: x.text.trim().into(), sub: x.sub.trim().into() }).filter(|x| !x.text.is_empty()).collect();
        v.sort_by(|a, b| a.at.total_cmp(&b.at));
        for x in &v {
            if !(x.at >= from - 0.001 && x.at < to - 0.3) {
                return Err(format!("{what}“{}”的时间 {} 秒不在这段视频里（{}–{} 秒）", x.text, x.at, r3(from), r3(to)));
            }
        }
        Ok(v)
    };
    let keys = cues(&i.keywords, "重点词")?;
    let chapters = cues(&i.chapters, "章节")?;
    let mut list: Vec<(Shot, f64)> = Vec::new();
    let add = |list: &mut Vec<(Shot, f64)>, kind: &'static str, label: &str, at: f64, len: f64, v: V| list.push((Shot { kind, label: label.into(), length: r3(len), v }, r3(at)));
    let (title, sub) = (c.txt("title"), c.txt("sub"));
    if !title.is_empty() {
        let (t, s) = if !sub.is_empty() { (title, sub) } else { split(&title.replacen('\n', "|", 1)) };
        let len = 3.2f64.min(length).min((keys.first().map_or(f64::INFINITY, |k| k.at) - from).max(1.2));
        add(&mut list, "talkTitle", "口播-标题", from, len, V { title: t, sub: s, ..Default::default() });
    }
    let (person, role) = (c.txt("person"), c.txt("role"));
    if !person.is_empty() || !role.is_empty() {
        let mut busy: Vec<(f64, f64)> = list.iter().map(|(s, at)| (*at, at + s.length)).chain(keys.iter().map(|k| (k.at, k.at + 2.6))).collect();
        busy.sort_by(|a, b| a.0.total_cmp(&b.0));
        busy.push((to, to));
        let (mut at, mut gap) = (from, 0.0);
        for (a, b) in busy {
            gap = a - at;
            if gap >= 1.3 {
                break;
            }
            at = at.max(b);
        }
        let len = gap.min(3.4);
        if len < 1.3 {
            return Err("重点词排得太密，人名条没地方放：空出 2 秒，或者不填姓名".into());
        }
        add(&mut list, "talkName", "口播-人名条", at, len, V { person: person.clone(), role: role.clone(), ..Default::default() });
    }
    for (k, x) in keys.iter().enumerate() {
        let next = keys.get(k + 1).map_or(to, |n| n.at);
        let remaining = length - r3(r3(x.at) - from);
        add(&mut list, "talkKey", &format!("口播-重点{}", k + 1), x.at, (next - x.at).clamp(0.6, 2.6).min(remaining), V { text: x.text.clone(), sub: x.sub.clone(), right: k % 2 == 1, ..Default::default() });
    }
    let starts: Vec<f64> = chapters.iter().map(|x| r3(x.at - from)).collect();
    let mut segs: Vec<[f32; 2]> = starts.iter().enumerate().map(|(k, s)| [*s as f32, *starts.get(k + 1).unwrap_or(&length) as f32]).collect();
    let mut names: Vec<String> = chapters.iter().map(|x| x.text.clone()).collect();
    if segs.is_empty() || segs[0][0] > 0.05 {
        segs.insert(0, [0.0, segs.first().map_or(length as f32, |s| s[0])]);
        names.insert(0, String::new());
    } else {
        segs[0][0] = 0.0;
    }
    if i.bar != Some(false) {
        add(&mut list, "talkBar", "口播-进度条", from, length, V { segs, names, ..Default::default() });
    }
    let brand = c.txt("brand");
    if i.end != Some(false) && (!brand.is_empty() || c.logo.is_some()) {
        let who = [person, role].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let v = V { brand: brand.clone(), avatar: brand.chars().next().map(String::from).unwrap_or_default(), logo: c.logo, phone: c.txt("phone"), address: c.txt("address"), closing: c.txt("closing"), who, ..Default::default() };
        add(&mut list, "end", "口播-关注页", i.tail.unwrap_or(to).max(to), 3.8, v);
    }
    Ok(list)
}

fn convert(html: &str, wide: bool) -> Node {
    let doc = web::html::parse(html);
    let mut css = String::new();
    doc.styles(&mut css);
    let mut sheet = web::css::Sheet { wide, ..Default::default() };
    web::css::parse(&css, &mut sheet);
    let mut vars = HashMap::new();
    for r in &sheet.rules {
        if r.sel.parts.iter().all(|(_, c)| c.root && !c.body) {
            for d in r.decls.iter().filter(|d| d.name.starts_with("--")) {
                vars.insert(d.name.trim_start_matches("--").to_string(), d.value.clone());
            }
        }
    }
    fn body(e: &web::html::El) -> Option<&web::html::El> {
        e.kids.iter().find_map(|k| match k {
            web::html::H::El(x) if x.tag == "body" => Some(x),
            web::html::H::El(x) => body(x),
            _ => None,
        })
    }
    let b = body(&doc).expect("页面一定有 body");
    let mut c = web::conv::Conv { sheet: &sheet, defaults: HashMap::new(), field: None, found: vec![], kit: true };
    let mut chain = vec![(b, 0usize)];
    c.element(&mut chain, &web::conv::Inh::root(vars), None).unwrap_or_default()
}

fn max_len(s: &str) -> usize {
    ((s.chars().count() as f32 * 1.8).ceil() as usize + 2).clamp(6, 40)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub wide: bool,
    pub captions: bool,
}

pub fn make(set: &str, theme: &str, input: &MakeInput) -> Result<Made, String> {
    make_with(set, theme, input, Look::default())
}

pub fn make_with(set: &str, theme: &str, input: &MakeInput, look: Look) -> Result<Made, String> {
    let name = NAMES.iter().find(|n| n.0 == set).ok_or_else(|| format!("没有“{set}”这一套"))?.1;
    let th = THEMES.iter().find(|t| t.0 == set && t.1 == theme).or_else(|| THEMES.iter().find(|t| t.0 == set)).expect("每套都有配色");
    let colors: Vec<(&str, &str)> = VARS.iter().copied().zip(th.3.split(' ')).collect();
    let rgba = |k: &str| -> [u8; 4] { colors.iter().find(|c| c.0 == k).and_then(|c| crate::model::Color::hex(c.1)).and_then(|c| c.rgba()).unwrap_or([0, 0, 0, 255]) };
    let mut media: Vec<MediaIn> = Vec::new();
    let mut aspects: Vec<f32> = Vec::new();
    let mut push = |m: &MakeMedia| -> M {
        media.push(MediaIn { path: m.path.clone(), video: m.video, secs: m.video.then_some(m.secs) });
        aspects.push(if m.width > 0 && m.height > 0 { m.width as f32 / m.height as f32 } else { 4.0 / 3.0 });
        M { slot: media.len() - 1, video: m.video }
    };
    let ms: Vec<M> = input.photos.iter().map(&mut push).collect();
    let logo = match &input.logo {
        Some(l) if l.video => return Err("头像要选一张图片".into()),
        Some(l) => Some(push(l)),
        None => None,
    };
    let c = Ctx { input, media: ms, logo };
    let goods = set == "product";
    let (placed, start): (Vec<(Shot, f64)>, f64) = match set {
        "talk" => (talk_shots(&c)?, input.from),
        _ => {
            let mut shots = if set == "promo" { promo_shots(&c)? } else { car_shots(&c, goods)? };
            let last = shots.len() - 1;
            for (i, s) in shots.iter_mut().enumerate() {
                if s.v.enter.is_empty() {
                    s.v.enter = if i > 0 { "road" } else { "none" }.into();
                }
                if s.v.leave.is_empty() {
                    s.v.leave = if i < last { "road" } else { "none" }.into();
                }
            }
            let mut at = 0.0;
            let out = shots.into_iter().map(|s| {
                let a = at;
                at += s.length;
                (s, a)
            });
            (out.collect(), 0.0)
        }
    };
    let subs = look.captions && !look.wide && set != "talk";
    let mut placed = placed;
    for (s, _) in &mut placed {
        s.v.wide = look.wide;
        s.v.subs = subs;
    }
    let stage = if look.wide { Size { w: 1920.0, h: 1080.0 } } else { Size { w: 1080.0, h: 1920.0 } };
    let css_vars: Vec<(String, &str)> = colors.iter().map(|(k, v)| (format!("--{k}"), *v)).collect();
    let mut clips = Vec::new();
    let mut fields = Vec::new();
    let mut slots: BTreeMap<usize, Slot> = BTreeMap::new();
    let mut tracks: Vec<f64> = Vec::new();
    let mut total: f64 = 0.0;
    for (i, (s, at)) in placed.iter().enumerate() {
        let at = r3(at - start);
        let mut h = H { goods, page: &format!("s{}", i + 1), fields: vec![] };
        let page = pages::page(s.kind, &s.v, &mut h);
        let html = pages::html(&page, &css_vars.iter().map(|(k, v)| (k.as_str(), *v)).collect::<Vec<_>>(), s.length as f32, goods, look.wide);
        let mut root = convert(&html, look.wide);
        motion::apply(&mut root, s.kind, &s.v, s.length as f32, &aspects, (stage.w, stage.h), &rgba);
        for (id, label, text) in h.fields {
            fields.push(Field { id, label, max_len: max_len(&text), default: text });
        }
        let mut used = Vec::new();
        collect_slots(&root, &mut used);
        for slot in used {
            let entry = slots.entry(slot).or_insert_with(|| Slot { label: if Some(slot) == c.logo.map(|l| l.slot) { "头像".into() } else { format!("照片{}", slot + 1) }, start: at, beats: s.length, fit: Fit::Cover, speed: 1.0 });
            if let Some(secs) = media.get(slot).filter(|m| m.video).and_then(|m| m.secs) {
                entry.beats = entry.beats.max(r3(at + s.length - entry.start));
                entry.speed = (secs / entry.beats).clamp(0.1, 1.0);
            }
        }
        let track = tracks.iter().position(|end| *end <= at + 0.0015).unwrap_or_else(|| {
            tracks.push(0.0);
            tracks.len() - 1
        });
        tracks[track] = at + s.length;
        total = total.max(at + s.length);
        clips.push(Clip { track: track as u32, start: at, beats: s.length, name: s.label.clone(), body: Body::Layer { root: Box::new(root) } });
    }
    let n_slots = slots.keys().next_back().map_or(0, |k| k + 1);
    let slots: Vec<Slot> = (0..n_slots).map(|k| slots.remove(&k).unwrap_or(Slot { label: format!("照片{}", k + 1), start: 0.0, beats: 0.0, fit: Fit::Cover, speed: 1.0 })).collect();
    let missing: Vec<String> = match set {
        "product" => [("price", "价格"), ("shop", "店名"), ("cta", "行动按钮")].to_vec(),
        "car" => [("price", "日租价"), ("phone", "电话"), ("brand", "店名")].to_vec(),
        "promo" => [("phone", "电话"), ("now", "现价"), ("brand", "店名")].to_vec(),
        _ => vec![],
    }
    .into_iter()
    .filter(|(k, _)| c.txt(k).is_empty())
    .map(|(_, z)| format!("没填{z}，片子里就没放"))
    .collect();
    let template = Template {
        id: format!("make-{set}"),
        name: name.into(),
        group: "make".into(),
        about: String::new(),
        stage,
        music: Music { id: String::new(), file: String::new(), license: String::new(), beat: 1.0, from: 0.0 },
        beats: r3(total),
        cover: r3(placed.first().map_or(0.0, |p| p.0.length * 0.62)),
        talk: set == "talk",
        themes: vec![Theme { name: th.2.into(), vars: colors.iter().map(|(k, v)| (k.to_string(), v.to_string())).chain([("font".to_string(), "hei".to_string())]).collect() }],
        placeholder: vec![],
        fields,
        slots,
        clips,
        fonts: vec![],
        samples: vec![],
    };
    Ok(Made { template, media, start, shots: placed.iter().map(|p| p.0.label.clone()).collect(), missing })
}

#[doc(hidden)]
pub fn debug_plan(set: &str, input: &MakeInput) -> Result<Vec<serde_json::Value>, String> {
    use serde_json::json;
    let mut media: Vec<MakeMedia> = input.photos.clone();
    if let Some(l) = &input.logo {
        media.push(l.clone());
    }
    let ms: Vec<M> = input.photos.iter().enumerate().map(|(i, m)| M { slot: i, video: m.video }).collect();
    let logo = input.logo.as_ref().map(|l| M { slot: ms.len(), video: l.video });
    let c = Ctx { input, media: ms, logo };
    let placed: Vec<(Shot, f64)> = match set {
        "talk" => talk_shots(&c)?,
        _ => {
            let mut shots = if set == "promo" { promo_shots(&c)? } else { car_shots(&c, set == "product")? };
            let last = shots.len() - 1;
            let mut at = 0.0;
            shots
                .drain(..)
                .enumerate()
                .map(|(i, mut s)| {
                    if s.v.enter.is_empty() {
                        s.v.enter = if i > 0 { "road" } else { "none" }.into();
                    }
                    if s.v.leave.is_empty() {
                        s.v.leave = if i < last { "road" } else { "none" }.into();
                    }
                    let a = at;
                    at += s.length;
                    (s, a)
                })
                .collect()
        }
    };
    let url = |m: Option<M>| m.map(|m| json!({ "url": format!("file://{}", media[m.slot].path), "video": m.video }));
    Ok(placed
        .iter()
        .map(|(s, at)| {
            let v = &s.v;
            let mut o = json!({
                "brand": v.brand, "name": v.name, "slogan": v.slogan, "point": v.point, "desc": v.desc, "bare": v.bare, "n": v.n, "first": v.first,
                "enter": v.enter, "leave": v.leave, "prev": url(v.prev), "media": url(v.media), "wide": v.wide, "points": v.points, "price": v.price,
                "priceLabel": v.price_label, "priceUnit": v.price_unit, "note": v.note, "still": url(v.still), "closing": v.closing, "cta": v.cta,
            });
            let more = json!({
                "avatar": v.avatar, "logo": url(v.logo).map(|x| x["url"].clone()), "phone": v.phone, "address": v.address, "who": v.who, "title": v.title,
                "headline": v.headline, "until": v.until, "offers": v.offers, "shots": v.shots.iter().map(|m| url(Some(*m))).collect::<Vec<_>>(),
                "was": v.was, "now": v.now, "wasLabel": v.was_label, "nowLabel": v.now_label, "deadline": v.deadline, "deadlineLabel": v.deadline_label,
            });
            let rest = json!({
                "button": v.button, "sub": v.sub, "person": v.person, "role": v.role, "text": v.text, "right": v.right, "segs": v.segs, "names": v.names,
                "V": { "v": v.vv, "pv": v.pv, "i": v.vi, "was": !v.was.is_empty(), "n": v.offers.len(), "segs": v.segs },
            });
            for x in [more, rest] {
                if let (Some(a), serde_json::Value::Object(b)) = (o.as_object_mut(), x) {
                    a.extend(b);
                }
            }
            json!({ "kind": s.kind, "label": s.label, "at": at, "length": s.length, "v": o })
        })
        .collect())
}

fn collect_slots(n: &Node, out: &mut Vec<usize>) {
    if let crate::model::Kind::Media { slot, .. } = n.kind {
        if !out.contains(&slot) {
            out.push(slot);
        }
    }
    for c in &n.children {
        collect_slots(c, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 价格拆数字和单位() {
        assert_eq!(price_of("398元/天"), ("398".into(), "元/天".into()));
        assert_eq!(price_of("¥39.9"), ("¥39.9".into(), "".into()));
        assert_eq!(price_of("198-298 元起"), ("198-298".into(), "元起".into()));
        assert_eq!(price_of("面议"), ("面议".into(), "".into()));
        assert_eq!(split("车况透明|一车一检"), ("车况透明".into(), "一车一检".into()));
    }
}
