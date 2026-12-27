
use std::fmt::Write as _;

pub const FRAMES: [(&str, [[f32; 4]; 2]); 7] = [
    ("open", [[0.4, 6.76, 10.0, 8.6], [8.9, 1.2, 9.5, 7.7]]),
    ("shot", [[0.3, 2.6, 10.2, 9.0], [0.8, 1.1, 11.4, 7.8]]),
    ("list", [[0.4, 1.54, 10.0, 5.8], [0.8, 1.2, 7.8, 7.7]]),
    ("few", [[0.4, 1.54, 10.0, 7.2], [0.8, 1.2, 7.8, 7.7]]),
    ("one", [[0.4, 1.54, 10.0, 8.8], [0.8, 1.2, 7.8, 7.7]]),
    ("deal", [[0.6, 1.54, 9.6, 5.2], [0.8, 1.1, 7.4, 7.8]]),
    ("cost", [[0.4, 9.3, 10.0, 6.06], [11.0, 1.1, 7.4, 7.8]]),
];
pub const HERO: f32 = 0.47;
pub const SUBS: f32 = 0.9;

pub fn frame(which: &str, wide: bool) -> [f32; 4] {
    FRAMES.iter().find(|f| f.0 == which).map(|f| f.1).unwrap_or(FRAMES[1].1)[wide as usize]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M {
    pub slot: usize,
    pub video: bool,
}

#[derive(Clone, Debug, Default)]
pub struct V {
    pub brand: String,
    pub name: String,
    pub slogan: String,
    pub point: String,
    pub desc: String,
    pub bare: bool,
    pub n: usize,
    pub first: bool,
    pub enter: String,
    pub leave: String,
    pub prev: Option<M>,
    pub media: Option<M>,
    pub wide: bool,
    pub points: Vec<String>,
    pub price: String,
    pub price_label: String,
    pub price_unit: String,
    pub note: String,
    pub still: Option<M>,
    pub closing: String,
    pub cta: String,
    pub avatar: String,
    pub logo: Option<M>,
    pub phone: String,
    pub address: String,
    pub who: String,
    pub title: String,
    pub headline: String,
    pub until: String,
    pub offers: Vec<String>,
    pub shots: Vec<M>,
    pub was: String,
    pub now: String,
    pub was_label: String,
    pub now_label: String,
    pub deadline: String,
    pub deadline_label: String,
    pub button: String,
    pub sub: String,
    pub person: String,
    pub role: String,
    pub text: String,
    pub right: bool,
    pub segs: Vec<[f32; 2]>,
    pub names: Vec<String>,
    pub subs: bool,
    pub vv: i32,
    pub pv: i32,
    pub vi: i32,
}

pub struct H<'a> {
    pub goods: bool,
    pub page: &'a str,
    pub fields: Vec<(String, String, String)>,
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "<br>")
}

pub fn t(src: &str, vals: &[(&str, String)]) -> String {
    let mut out = src.to_string();
    for (k, v) in vals {
        out = out.replace(&format!("${{{k}}}"), v);
    }
    out
}

fn n(v: f32) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl H<'_> {
    pub fn text(&mut self, name: &str, cls: &str, text: &str, lines: u32, more: &str, attr: &str) -> String {
        if text.is_empty() {
            return String::new();
        }
        let id = format!("{}.{cls}", self.page);
        self.fields.push((id.clone(), name.to_string(), text.to_string()));
        format!("<div class=\"{cls} {more}\" data-fit=\"{lines}\" data-field=\"{id}\" {attr}>{}</div>", esc(text))
    }
    pub fn img(&self, cls: &str, m: M) -> String {
        format!("<img class=\"{cls}\" data-slot=\"{}\">", m.slot)
    }
    pub fn photo(&self, m: Option<M>, cls: &str) -> String {
        let ph = if cls == "prev" { "phprev" } else { "ph" };
        match m {
            None => format!("<div class=\"photo {cls}\">{}</div>", if self.goods { STAND } else { ROAD }),
            Some(m) if m.video => format!("<div class=\"photo {cls} hole\">{}</div>", self.img("vid", m)),
            Some(m) => format!("<div class=\"photo {cls}\">{}</div>", self.img(ph, m)),
        }
    }
    fn art(&self) -> &'static str {
        if self.goods {
            SHAPES
        } else {
            CURVE
        }
    }
}

fn back(m: Option<M>, cls: &str) -> String {
    match m {
        Some(m) if !m.video => format!("<img class=\"blur {cls}\" data-slot=\"{}\">", m.slot),
        _ => String::new(),
    }
}

fn rect(r: [f32; 4]) -> String {
    format!("left:{}rem;top:{}rem;width:{}rem;height:{}rem;", n(r[0]), n(r[1]), n(r[2]), n(r[3]))
}
fn frame_css(k: &str, wide: bool) -> String {
    format!(".photo{{{}}}", rect(frame(k, wide)))
}

pub const KIT_CSS: &str = r#"
* { box-sizing: border-box; margin: 0; padding: 0; }
body { width: 100vw; height: 100vh; overflow: hidden; position: relative; color: var(--ink); font: 600 .5rem/1.25 "PingFang SC", "Hiragino Sans GB", sans-serif; }
#bg { position: absolute; inset: 0; overflow: hidden; background: var(--bg); }
#bg svg, #bg .blur { position: absolute; inset: 0; width: 100%; height: 100%; }
#bg .r1 { fill: none; stroke: color-mix(in srgb, var(--ink) 7%, transparent); stroke-width: 330; }
#bg .r2 { fill: none; stroke: color-mix(in srgb, var(--bg) 80%, #fff); stroke-width: 14; stroke-dasharray: 110 90; }
#bg .blur { object-fit: cover; filter: blur(.45rem) saturate(1.15); scale: 1.2; opacity: .5; }
#bg .veil { position: absolute; inset: 0; background: linear-gradient(color-mix(in srgb, var(--bg) 60%, transparent), color-mix(in srgb, var(--bg) 92%, transparent) 72%); }
#cam { position: absolute; left: 50%; top: 50%; width: 10.8rem; height: 19.2rem; margin: -9.6rem 0 0 -5.4rem; }
#cam > * { position: absolute; }
@media (min-aspect-ratio: 1/1) { #cam { width: 19.2rem; height: 10.8rem; margin: -5.4rem 0 0 -9.6rem; } }
#road { position: absolute; left: -35vw; top: -2vh; width: 170vw; height: 104vh; background: var(--road); border: solid var(--acc); border-width: 0 1.1rem; }
#road i { position: absolute; left: 0; right: 0; height: .34rem; background: repeating-linear-gradient(90deg, #fff 0 2.2rem, transparent 2.2rem 4rem); }
[data-fit] { font-size: calc(var(--fs) * var(--fit, 1)); }
[data-fit="1"] { white-space: nowrap; }
.big { -webkit-text-stroke: .022em currentColor; paint-order: stroke fill; letter-spacing: -.01em; }
.photo { overflow: hidden; border-radius: .34rem; box-shadow: 0 .26rem .7rem rgba(0, 0, 0, .26); transform-origin: 50% 60%; }
.photo > img, .photo > svg { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; display: block; }
.photo.hole { box-shadow: 0 0 0 .07rem var(--card), 0 .26rem .7rem rgba(0, 0, 0, .26); background: none; }
.plate { background: var(--plate); color: var(--ptxt); border-radius: .16rem; box-shadow: inset 0 0 0 .05rem var(--plate), inset 0 0 0 .08rem var(--ptxt); }
.chip { --fs: .42rem; padding: .12rem .38rem; width: max-content; max-width: 100%; letter-spacing: .04em; }
"#;

const CHECK: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3.4" stroke-linecap="round" stroke-linejoin="round"><path class="tickp" d="M20 6 9 17l-5-5"/></svg>"#;
const PHONE: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72 12.84 12.84 0 0 0 .7 2.81 2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45 12.84 12.84 0 0 0 2.81.7A2 2 0 0 1 22 16.92z"/></svg>"#;
pub const ROAD: &str = r#"<svg class="rs" viewBox="0 0 1000 720" preserveAspectRatio="xMidYMid slice"><rect width="1000" height="720" fill="color-mix(in srgb, var(--acc) 26%, var(--bg))"/><circle class="sun" cx="690" cy="300" r="112" fill="var(--acc)"/><path d="M0 360 L0 300 Q 150 215 310 290 T 620 270 T 1000 300 L1000 360Z" fill="color-mix(in srgb, var(--ink) 34%, var(--bg))"/><rect y="358" width="1000" height="362" fill="color-mix(in srgb, var(--ink) 16%, var(--bg))"/><path d="M486 358 L514 358 L1080 720 L-80 720Z" fill="var(--road)"/><path d="M486 358 L490 358 L-20 720 L-80 720Z M514 358 L510 358 L1020 720 L1080 720Z" fill="var(--acc)"/><g class="dash"></g></svg>"#;
const CURVE: &str = r#"<svg viewBox="0 0 1080 1920" preserveAspectRatio="xMidYMid slice"><path class="r1" d="M-260 1780 C 320 1560 120 1080 600 860 S 1240 360 1320 -160"/><path class="r2" d="M-260 1780 C 320 1560 120 1080 600 860 S 1240 360 1320 -160"/></svg>"#;
const SHAPES: &str = r#"<i class="sh s1"></i><i class="sh s2"></i><i class="sh s3"></i><i class="sh s4"></i>"#;
pub const STAND: &str = r##"<svg viewBox="0 0 1000 720" preserveAspectRatio="xMidYMid slice"><rect width="1000" height="720" fill="color-mix(in srgb, var(--acc) 22%, var(--bg))"/><path d="M280 600V300a220 220 0 0 1 440 0V600Z" fill="color-mix(in srgb, var(--acc) 46%, var(--bg))"/><circle cx="800" cy="200" r="64" fill="var(--plate)"/><circle cx="176" cy="420" r="40" fill="var(--card)"/><rect y="600" width="1000" height="120" fill="color-mix(in srgb, var(--acc) 34%, var(--bg))"/><path d="M250 585V640a250 46 0 0 0 500 0V585Z" fill="color-mix(in srgb, var(--ci) 18%, var(--card))"/><ellipse cx="500" cy="585" rx="250" ry="46" fill="var(--card)"/><g class="bag"><path d="M386 300H614L644 590H356Z" fill="var(--acc)"/><path d="M560 300H614L644 590H590Z" fill="#000" opacity=".14"/><path d="M446 350V272a54 54 0 0 1 108 0V350" fill="none" stroke="var(--plate)" stroke-width="16" stroke-linecap="round"/><path d="M440 470l40 42 78-86" fill="none" stroke="var(--on)" stroke-width="26" stroke-linecap="round" stroke-linejoin="round"/></g></svg>"##;
const TICKET: &str = r#"<path d="M-400 -190H400V-48a48 48 0 0 0 0 96V190H-400V48a48 48 0 0 0 0 -96Z" fill="var(--acc)"/><path d="M-170 -150V150" stroke="var(--bg)" stroke-width="10" stroke-dasharray="26 22"/>"#;
const RAYS: &str = ".deco{opacity:.2} @media (min-aspect-ratio:1/1){.deco{display:none}} #bg{background:var(--bg)} .rays{position:absolute;left:50%;top:42%;width:300vmax;height:300vmax;margin:-150vmax;background:repeating-conic-gradient(color-mix(in srgb,var(--acc) 26%,var(--bg)) 0 7.5deg,transparent 7.5deg 15deg);-webkit-mask:radial-gradient(circle,#0000 3rem,#000 16rem)}";

fn deco(k: usize) -> String {
    let sets = [[[860.0, 300.0, 22.0, 1.05], [190.0, 1560.0, -20.0, 1.5]], [[170.0, 250.0, -18.0, 1.1], [900.0, 1600.0, 16.0, 1.45]], [[900.0, 230.0, 18.0, 1.05], [250.0, 1640.0, -15.0, 1.4]]];
    let mut s = String::from(r#"<svg class="deco" viewBox="0 0 1080 1920" preserveAspectRatio="xMidYMid slice">"#);
    for [x, y, a, k] in sets[k] {
        let _ = write!(s, r#"<g transform="translate({x} {y}) rotate({a}) scale({k})"><g class="tk">{TICKET}</g></g>"#);
    }
    s + "</svg>"
}

#[derive(Default)]
pub struct Page {
    pub bg: Option<String>,
    pub body: String,
    pub css: String,
    pub tall: String,
    pub wide: String,
}

fn end_face(v: &V) -> f32 {
    if !v.phone.is_empty() {
        if !v.cta.is_empty() { 2.9 } else { 4.0 }
    } else if !v.closing.is_empty() || !v.cta.is_empty() {
        if !v.closing.is_empty() && !v.cta.is_empty() { 5.0 } else { 6.0 }
    } else {
        7.4
    }
}

fn end_tall(v: &V) -> String {
    let foot = if v.brand.is_empty() { 0.0 } else { 1.7 } + if v.phone.is_empty() { 0.0 } else { 1.75 } + if v.address.is_empty() { 0.0 } else { 1.75 };
    let btn = if v.button.is_empty() { 0.0 } else { 2.5 };
    let cal = 13.7 - foot - 0.6 - if btn > 0.0 { btn + 0.6 } else { 0.0 };
    let at = 1.6 + cal + 0.6;
    t(
        ".cal{left:.8rem;top:1.6rem;width:9.2rem;height:${cal}rem} .calt{height:1.9rem} .dl{--fs:.98rem} .dd{--fs:2.3rem} .tb{top:1.6rem;height:${cal}rem;display:flex;align-items:center} .ttl{--fs:2.8rem} .btn,.rip{left:.8rem;width:9.2rem;top:${at}rem;height:2.5rem;border-radius:1.25rem} .bt{--fs:1.3rem} .foot{top:${foot}rem;gap:.35rem} .brand2{--fs:1.35rem} .tel svg{width:.86rem;height:.86rem} .phone{--fs:1.2rem} .addr{--fs:.6rem}",
        &[("cal", n(cal)), ("at", n(at)), ("foot", n(at + if btn > 0.0 { btn + 0.6 } else { 0.0 }))],
    )
}

fn goods_css(kind: &str, v: &V) -> String {
    let mut s = String::from(".plate{border-radius:.5rem;box-shadow:inset 0 0 0 .035rem color-mix(in srgb,var(--ptxt) 45%,transparent)}
#bg .sh{position:absolute;display:block} #bg .s1{right:-20vmin;top:-16vmin;width:66vmin;height:66vmin;border-radius:50%;border:10vmin solid color-mix(in srgb,var(--acc) 15%,transparent)} #bg .s2{left:-30vmin;bottom:-24vmin;width:86vmin;height:86vmin;border-radius:50%;background:color-mix(in srgb,var(--acc) 13%,transparent)} #bg .s3{right:5vmin;bottom:7vmin;width:30vmin;height:22vmin;background:radial-gradient(circle,color-mix(in srgb,var(--ink) 24%,transparent) 28%,transparent 30%) 0 0/5vmin 5vmin} #bg .s4{left:-12vmin;top:38vh;width:70vmin;height:7vmin;border-radius:4vmin;rotate:-24deg;background:color-mix(in srgb,var(--plate) 22%,transparent)}
.lane i{transform:none;border-radius:.1rem} .bars i{transform:none}
@media (min-aspect-ratio:1/1){#bg .s3{bottom:-10vmin}}
");
    if kind == "carPrice" {
        s += &t(
            "#bg .s1{border-color:color-mix(in srgb,var(--on) 16%,transparent)} #bg .s2,#bg .s4{background:color-mix(in srgb,var(--on) 12%,transparent)}
.tagp{border-radius:.4rem;box-shadow:none;clip-path:polygon(12% 0,100% 0,100% 100%,12% 100%,0 50%);-webkit-mask:radial-gradient(circle .32rem at 8.5% 50%,#0000 97%,#000)} .tagp u{display:none} .sum{left:1.5rem;right:.5rem;top:${st}rem;bottom:${sb}rem;height:auto} .price{--fs:${pf}rem} .unit{left:1.5rem;right:.5rem;bottom:.42rem;--fs:.82rem}
@media (max-aspect-ratio:999/1000){.tagp{left:.4rem;width:10rem;height:${th}rem} .price{--fs:3.1rem} .sum{bottom:${sb2}rem} .unit{--fs:.95rem} .note{top:8.7rem} .photo{top:${pt}rem}}",
            &[
                ("st", n(if v.price_label.is_empty() { 0.5 } else { 1.2 })),
                ("sb", n(if v.price_unit.is_empty() { 0.5 } else { 1.45 })),
                ("pf", n(if v.price_unit.is_empty() { 3.0 } else { 2.5 })),
                ("th", n(if v.note.is_empty() { 5.4 } else { 5.0 })),
                ("sb2", n(if v.price_unit.is_empty() { 0.5 } else { 1.6 })),
                ("pt", n(if v.note.is_empty() { 9.2 } else { 10.2 })),
            ],
        );
    }
    s
}

pub fn page(kind: &str, v: &V, h: &mut H) -> Page {
    let goods = h.goods;
    let mut p = match kind {
        "carOpen" => {
            let out = if v.leave == "morph" { r#"data-out=".66 up""# } else { "" };
            let name = h.text(if goods { "产品名" } else { "车名" }, "name", &v.name, 2, "big", &format!(r#"data-in="0.1 wipe .55" {out}"#));
            let body = format!(
                r#"<div class="head">{}<div class="nbx" data-box>{name}</div>{}</div>{}"#,
                h.text("店名", "brand", &v.brand, 1, "plate chip", &format!(r#"data-in="0 left .4" {out}"#)),
                h.text("一句话介绍", "slogan", &v.slogan, 2, "", &format!(r#"data-in="0.55 up" {out}"#)),
                h.photo(v.media, "cur")
            );
            Page {
                bg: Some(format!(r#"{}<div class="veil"></div>{}"#, back(v.media, "now"), h.art())),
                body,
                css: frame_css("open", v.wide)
                    + ".head{left:.6rem;top:1.5rem;width:9.4rem;height:5rem;display:flex;flex-direction:column;justify-content:flex-end;align-items:flex-start;gap:.28rem}
      .nbx{width:100%} .name{--fs:1.7rem;line-height:1.14;width:100%} .slogan{--fs:.56rem;width:100%;line-height:1.3;color:color-mix(in srgb,var(--ink) 78%,var(--bg))}",
                tall: ".head{top:1.54rem;height:5rem;gap:.18rem} .chip{--fs:.5rem} .nbx{flex:1;min-height:0;display:flex;align-items:center} .name{--fs:2.5rem;line-height:1.12} .slogan{--fs:.6rem}".into(),
                wide: ".head{left:1rem;top:1.2rem;width:7.3rem;height:7.7rem;justify-content:center;gap:.4rem}".into(),
            }
        }
        "carShot" => {
            let cut_out = if v.leave == "cut" { r#"data-out=".2 up""# } else { "" };
            let lanes: String = (0..v.n).map(|i| format!(r#"<i class="ln{}"></i>"#, if (i as i32) < v.vi { " done" } else if i as i32 == v.vi { " cur" } else { "" })).collect();
            let body = format!(
                r#"{}{}<div class="tag">{}{}</div><div class="say"><div class="nbx" data-box>{}</div>{}</div><div class="lane">{lanes}</div>"#,
                if v.prev.is_some() { h.photo(v.prev, "prev") } else { String::new() },
                h.photo(v.media, "cur"),
                h.text("店名", "brand", &v.brand, 1, "plate chip", if v.first { r#"data-in="0 left .4""# } else { "" }),
                h.text(if goods { "产品名" } else { "车名" }, "name", if v.bare { "" } else { &v.name }, if v.wide { 2 } else { 1 }, "big", if v.first { r#"data-in="0 wipe .45""# } else { "" }),
                h.text("卖点", "point", &v.point, 2, "big", &format!(r#"data-in="0.12 wipe .45" {cut_out}"#)),
                h.text("卖点说明", "desc", &v.desc, 2, "", &format!(r#"data-in="0.3 up" {cut_out}"#)),
            );
            let has_desc = !v.desc.is_empty();
            Page {
                bg: Some(format!(r#"{}{}<div class="veil"></div>{}"#, back(v.prev, "was"), back(v.media, "now"), h.art())),
                body,
                css: frame_css("shot", v.wide)
                    + &t(
                        ".tag{left:.6rem;top:1.4rem;width:9.6rem;display:flex;align-items:center;gap:.3rem} .tag .brand{flex:none;max-width:5rem} .tag .name{--fs:.62rem;flex:1;min-width:0}
      .nbx{width:100%} .say{left:.6rem;top:11.05rem;width:8.9rem;display:flex;flex-direction:column;gap:.2rem} .point{--fs:${pf}rem;line-height:1.18;width:100%} .desc{--fs:.46rem;line-height:1.3;width:100%;color:color-mix(in srgb,var(--ink) 76%,var(--bg))}
      .lane{left:.6rem;top:10.66rem;display:flex;gap:.16rem;width:8.9rem} .lane i{flex:1;max-width:1.3rem;height:.15rem;transform:skewX(-28deg);background:color-mix(in srgb,var(--ink) 20%,transparent)} .lane i.done{background:var(--acc)}",
                        &[("pf", n(if has_desc { 0.82 } else { 0.98 }))],
                    ),
                tall: t(
                    ".tag{top:1.5rem} .chip{--fs:.46rem} .tag .name{--fs:.74rem} .lane{top:11.86rem;width:9.6rem} .lane i{max-width:none;height:.17rem} .say{top:12.15rem;width:9.6rem;height:3.2rem;gap:.1rem;justify-content:center} .nbx{flex:0 1 auto;min-height:0;max-height:${nh}rem;height:${nh}rem;display:flex;align-items:center} .point{--fs:1.75rem;line-height:1.16} .desc{--fs:.62rem}",
                    &[("nh", n(if has_desc { 2.3 } else { 3.2 }))],
                ),
                wide: ".tag{left:12.9rem;top:1.5rem;width:5.5rem;flex-direction:column;align-items:flex-start} .tag .name{flex:none;width:100%} .tag .brand{max-width:100%} .say{left:12.9rem;top:4rem;width:5.5rem} .point{--fs:.92rem} .lane{left:12.9rem;top:8.7rem;width:5.5rem}".into(),
            }
        }
        "carList" => {
            let k = v.points.len();
            let rows: String = v
                .points
                .iter()
                .enumerate()
                .map(|(i, p)| format!(r#"<div class="row"><div class="ck">{CHECK}</div><div class="cell" data-box>{}</div></div>"#, h.text(&format!("卖点{}", i + 1), &format!("x{}", i + 1), p, 3, "", "")))
                .collect::<Vec<_>>()
                .join("");
            let body = format!(r#"{}{}<div class="rows">{rows}</div>"#, h.photo(v.media, "cur"), h.text(if goods { "产品名" } else { "车名" }, "name", &v.name, 1, "big", r#"data-in="0 wipe .4""#));
            let tops = [0.0, 10.5, 10.5, 8.9];
            let rtops = [0.0, 12.0, 12.0, 10.4];
            Page {
                bg: Some(format!(r#"{}<div class="veil"></div>{}"#, back(v.media, "now"), h.art())),
                body,
                css: frame_css(if k > 3 { "list" } else if k > 2 { "few" } else { "one" }, v.wide)
                    + ".name{left:.6rem;top:6.95rem;width:9rem;--fs:.86rem}
      .rows{left:.6rem;top:8.2rem;width:9rem;height:5.4rem;display:flex;flex-direction:column;gap:.16rem}
      .row{flex:1 1 0;min-height:0;max-height:1.5rem;display:flex;align-items:stretch;border-radius:.22rem;overflow:hidden;background:var(--card);color:var(--ci);box-shadow:0 .08rem .24rem rgba(0,0,0,.12)}
      .ck{flex:none;width:1.1rem;display:grid;place-items:center;background:var(--acc);color:var(--on)} .ck svg{width:.56rem;stroke-dasharray:24}
      .cell{flex:1;min-width:0;display:flex;align-items:center;padding:0 .3rem} .cell>div{--fs:.62rem;line-height:1.16;width:100%}",
                wide: ".name{left:9.2rem;top:1.2rem} .rows{left:9.2rem;top:2.6rem;width:9.2rem;height:6.3rem}".into(),
                tall: t(
                        ".name{top:${nt}rem;width:9.6rem;--fs:1.08rem} .rows{top:${rt}rem;bottom:3.84rem;height:auto;width:9.6rem;gap:.18rem} .row{max-height:${rm}rem} .ck{width:1.3rem} .ck svg{width:.7rem} .cell>div{--fs:${cf}rem}",
                        &[
                            ("nt", n(*tops.get(k).unwrap_or(&7.5))),
                            ("rt", n(*rtops.get(k).unwrap_or(&9.0))),
                            ("rm", n(if k < 3 { 3.3 } else { 2.0 })),
                            ("cf", n(if k < 2 { 1.2 } else { 0.86 })),
                        ],
                    ),
            }
        }
        "carPrice" => {
            let body = format!(
                r#"<div class="nb" data-box>{}</div>{}<div class="tagp plate" data-in="0.12 slam .38"><u></u><u></u><u></u><u></u>{}<div class="sum">{}</div>{}</div>{}"#,
                h.text(if goods { "产品名" } else { "车名" }, "name", &v.name, 2, "big", r#"data-in="0 up .35""#),
                h.photo(v.media, "cur"),
                h.text("价格前的字", "label", &v.price_label, 1, "", ""),
                h.text("价格", "price", &v.price, 1, "", ""),
                h.text("价格后的字", "unit", &v.price_unit, 1, "", ""),
                h.text("价格说明", "note", &v.note, 2, "", r#"data-in="0.9 up""#),
            );
            let has_note = !v.note.is_empty();
            Page {
                bg: Some(format!(r#"{}<div class="tint"></div>{}"#, back(v.media, "now"), h.art())),
                body,
                css: t(".photo{display:none} #bg{background:var(--acc)} #bg .blur{opacity:1} .tint{position:absolute;inset:0;background:color-mix(in srgb,var(--acc) 74%,transparent)} #bg .r1{stroke:color-mix(in srgb,var(--on) 12%,transparent)} #bg .r2{stroke:color-mix(in srgb,var(--on) 30%,transparent)}
      .nb{left:.6rem;top:2.1rem;width:9.6rem;height:2.5rem;display:flex;align-items:flex-end} .name{width:100%;--fs:1.15rem;line-height:1.16;text-align:center;color:var(--on)}
      .tagp{left:.6rem;top:4.9rem;width:9.6rem;height:5rem;border-radius:.46rem;box-shadow:inset 0 0 0 .12rem var(--plate),inset 0 0 0 .19rem var(--ptxt),0 .4rem 1rem rgba(0,0,0,.34)}
      .tagp>*{position:absolute} .tagp u{width:.26rem;height:.26rem;border-radius:50%;background:var(--ptxt);opacity:.85} u:nth-of-type(1){left:.5rem;top:.48rem} u:nth-of-type(2){right:.5rem;top:.48rem} u:nth-of-type(3){left:.5rem;bottom:.48rem} u:nth-of-type(4){right:.5rem;bottom:.48rem}
      .label{left:1.1rem;right:1.1rem;top:.52rem;--fs:.62rem;text-align:center;letter-spacing:.06em}
      .sum{left:.5rem;right:.5rem;top:1.35rem;height:2.5rem;display:flex;justify-content:center;align-items:center} .price{--fs:2.35rem;line-height:1;white-space:nowrap;-webkit-text-stroke:.022em currentColor} .price{max-width:100%}
      .unit{left:1.1rem;right:1.1rem;bottom:.5rem;--fs:.62rem;text-align:center}
      .note{left:.8rem;top:10.5rem;width:9.2rem;--fs:.62rem;line-height:1.35;text-align:center;color:var(--on)}", &[]),
                tall: t(".photo{display:block;left:.4rem;top:${pt}rem;width:10rem;bottom:3.84rem} .nb{top:1.3rem;height:2rem} .name{--fs:1.7rem} .tagp{top:3.5rem;height:4.9rem} .label{--fs:.74rem;top:.44rem} .sum{top:1.3rem;height:2.5rem} .price{--fs:2.6rem} .unit{--fs:.74rem;bottom:.36rem} .note{top:8.55rem;--fs:.58rem;line-height:1.25}", &[("pt", n(if has_note { 10.0 } else { 8.7 }))]),
                wide: ".nb{left:2rem;top:.5rem;width:15.2rem;height:1.7rem} .tagp{left:4.8rem;top:2.3rem} .note{left:3rem;top:7.5rem;width:13.2rem}".into(),
            }
        }
        "end" => {
            let face = end_face(v);
            let av = if v.logo.is_some() || !v.brand.is_empty() {
                let inner = match v.logo {
                    Some(m) => h.img("logo", m),
                    None => h.text("头像里的字", "avt", &v.avatar, 1, "", ""),
                };
                format!(r##"<div class="av"><div class="ring"></div><div class="face">{inner}</div><div class="dot"><svg viewBox="0 0 48 48" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"><path class="plus" d="M24 13V35M13 24H35"/><path class="tick" pathLength="1" stroke-dasharray="1" d="M14 25l7.5 7L35 17"/></svg></div></div>"##)
            } else {
                h.photo(v.still, "cur")
            };
            let body = format!(
                r#"<div class="col">{}{av}{}{}{}{}{}</div>"#,
                h.text("结束语", "closing", &v.closing, 2, "big", r#"data-in="0 wipe .4""#),
                h.text("店名", "brand2", &v.brand, 1, "big", r#"data-in="0 up .35""#),
                h.text("身份", "who", &v.who, 1, "", r#"data-in="0.1 up""#),
                if v.cta.is_empty() { String::new() } else { format!(r#"<div class="go" data-in="0.1 pop .45">{}</div>"#, h.text("按钮文字", "cta", &v.cta, 2, "big", "")) },
                if v.phone.is_empty() { String::new() } else { format!(r#"<div class="tel plate" data-in="0.18 pop .45">{PHONE}{}</div>"#, h.text("电话", "phone", &v.phone, 1, "big", "")) },
                h.text("地址", "addr", &v.address, 2, "", r#"data-in="0.4 up""#),
            );
            let bf = if v.phone.is_empty() { 2.4 } else if v.cta.is_empty() { 1.8 } else { 1.4 };
            Page {
                bg: Some(h.art().to_string()),
                body,
                css: t(".col{left:.6rem;top:2rem;width:9.6rem;height:11.6rem;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:.46rem;text-align:center}
      .closing{--fs:.98rem;line-height:1.24;width:100%;margin-bottom:.2rem} .av{flex:none;position:relative;width:3.1rem;height:3.1rem;margin-bottom:.5rem} .face{position:absolute;inset:0;border-radius:50%;background:var(--acc);color:var(--on);border:.1rem solid #fff;box-shadow:0 .16rem .5rem rgba(0,0,0,.25);display:grid;place-items:center;overflow:hidden} .face img{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;background:#fff} .avt{--fs:1.75rem;max-width:84%}
      .dot{position:absolute;left:50%;bottom:-.42rem;width:.96rem;height:.96rem;margin-left:-.48rem;border-radius:50%;background:#fe2c55;border:.06rem solid #fff;box-shadow:0 .08rem .24rem rgba(254,44,85,.45)} .dot svg{position:absolute;inset:0;width:100%;height:100%;display:block} .ring{position:absolute;inset:0;border-radius:50%;border:.06rem solid #fe2c55;opacity:0}
      .go{background:var(--acc);color:var(--on);border-radius:2rem;padding:.3rem .9rem;max-width:100%} .cta{--fs:.96rem;max-width:100%;line-height:1.2;text-align:center} .col .photo{position:relative;flex:none;width:8.8rem;height:6.6rem} .brand2{--fs:1.2rem;width:100%;line-height:1.2} .who{--fs:.54rem;width:100%;color:color-mix(in srgb,var(--ink) 74%,var(--bg))}
      .tel{display:flex;align-items:center;gap:.28rem;padding:.26rem .5rem;border-radius:.26rem;max-width:100%} .tel svg{width:.7rem;height:.7rem;flex:none} .phone{--fs:.92rem;min-width:0}
      .addr{--fs:.46rem;line-height:1.4;width:100%;color:color-mix(in srgb,var(--ink) 78%,var(--bg))}", &[]),
                tall: t(".col{top:1.54rem;height:13.8rem;gap:.5rem} .closing{--fs:1.35rem} .av{width:${face}rem;height:${face}rem;margin-bottom:.6rem} .avt{--fs:${avt}rem} .go{padding:.4rem 1.1rem} .cta{--fs:1.3rem} .dot{width:1.3rem;height:1.3rem;margin-left:-.65rem;bottom:-.6rem} ${gap} .brand2{--fs:${bf}rem} .who{--fs:.68rem} .tel{padding:.36rem .6rem} .tel svg{width:.9rem;height:.9rem} .phone{--fs:1.2rem} .addr{--fs:.6rem}", &[("face", n(face)), ("avt", n(face * 0.55)), ("gap", if v.phone.is_empty() { ".col{gap:.9rem}".into() } else { String::new() }), ("bf", n(bf))]),
                wide: t(".col{left:2rem;top:.4rem;width:15.2rem;height:8.8rem;gap:.32rem} .col .photo{width:5.6rem;height:3.6rem} .av{width:${a}rem;height:${a}rem} .avt{--fs:${f}rem} .closing{--fs:.86rem} .brand2{--fs:1rem}", &[("a", n(if v.cta.is_empty() { 2.4 } else { 1.8 })), ("f", n(if v.cta.is_empty() { 1.4 } else { 1.0 }))]),
            }
        }
        "promoOpen" if v.media.is_some() => {
            let m = v.media.unwrap();
            let body = format!(
                r#"{}<div class="stk"><div class="title" data-in="0.06 slam .36">{}</div>{}{}</div>"#,
                h.text("店名", "brand", &v.brand, 1, "plate chip", r#"data-in="0 left .4""#),
                h.text("活动标题", "tt", &v.title, 2, "big", ""),
                if v.headline.is_empty() { String::new() } else { format!(r#"<div class="rib" data-in="0.45 wipe .45" data-box>{}</div>"#, h.text("优惠一句话", "rtx", &v.headline, 1, "", "")) },
                h.text("时间", "until", &v.until, 1, "", r#"data-in="0.75 up""#),
            );
            let hh = HERO * if v.subs && !v.wide { SUBS } else { 1.0 } * 100.0;
            Page {
                bg: Some(format!(r#"{}<div class="shade"></div>"#, if m.video { format!(r#"<div class="top hole">{}</div>"#, h.img("vid", m)) } else { format!(r#"<div class="top">{}</div>"#, h.img("ph", m)) })),
                body,
                css: t("#bg{background:var(--bg)} .top{position:absolute;left:0;top:0;width:100%;height:${h}%;overflow:hidden} .top img{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;display:block} .shade{position:absolute;inset:0;background:linear-gradient(transparent ${a}%,color-mix(in srgb,var(--bg) 84%,transparent) ${b}%,var(--bg) ${c}%)}
    .brand{left:.6rem;top:1.54rem} .chip{--fs:.54rem} .stk{left:.5rem;width:9.8rem;top:7.2rem;height:8.16rem;display:flex;flex-direction:column;justify-content:flex-end;align-items:center;gap:.42rem} .title{width:100%} .tt{--fs:1.95rem;line-height:1.12;width:100%;text-align:center}
    .rib{flex:none;width:100%;height:1.8rem;background:var(--acc);color:var(--on);rotate:-3deg;display:flex;align-items:center;justify-content:center;padding:0 .5rem} .rtx{--fs:1.1rem;line-height:1.15;width:100%;text-align:center} .until{flex:none;max-width:100%;--fs:.74rem;padding:.24rem .7rem;border-radius:1rem;background:var(--plate);color:var(--ptxt)}", &[("h", n(hh)), ("a", n(hh * 0.74)), ("b", n(hh * 0.91)), ("c", n(hh * 0.98))]),
                wide: ".top{height:100%} .shade{background:linear-gradient(90deg,var(--bg) 30%,color-mix(in srgb,var(--bg) 84%,transparent) 48%,transparent 76%)} .brand{left:1rem;top:.9rem} .stk{left:1rem;top:2.1rem;width:9rem;height:6.8rem;justify-content:center;align-items:flex-start;gap:.35rem} .tt{--fs:1.6rem;text-align:left} .rib{height:1.4rem} .rtx{--fs:.86rem} .until{--fs:.56rem}".into(),
                ..Default::default()
            }
        }
        "promoOpen" => {
            let body = format!(
                r#"{}<div class="title" data-in="0.06 slam .36" data-box>{}</div>{}{}"#,
                h.text("店名", "brand", &v.brand, 1, "plate chip", r#"data-in="0 left .4""#),
                h.text("活动标题", "tt", &v.title, 3, "big", ""),
                if v.headline.is_empty() { String::new() } else { format!(r#"<div class="rib" data-in="0.45 wipe .45" data-box>{}</div>"#, h.text("优惠一句话", "rtx", &v.headline, 1, "", "")) },
                h.text("时间", "until", &v.until, 1, "", r#"data-in="0.75 up""#),
            );
            let th = match (v.headline.is_empty(), v.until.is_empty()) {
                (false, false) => 6.9,
                (false, true) => 8.2,
                (true, false) => 9.8,
                (true, true) => 12.4,
            };
            Page {
                bg: Some(format!(r#"<div class="rays"></div>{}"#, deco(0))),
                body,
                css: RAYS.to_string()
                    + " .brand{left:.6rem;top:1.9rem} .title{left:.6rem;top:3rem;width:9.6rem;height:6.8rem;display:flex;align-items:center;justify-content:center} .tt{--fs:2.2rem;line-height:1.12;width:100%;text-align:center}
      .rib{left:.3rem;top:10.2rem;width:10.2rem;height:1.7rem;background:var(--acc);color:var(--on);rotate:-3deg;display:flex;align-items:center;justify-content:center;padding:0 .5rem} .rtx{--fs:.86rem;line-height:1.15;width:100%;text-align:center}
      .until{left:.6rem;top:12.7rem;width:9.6rem;--fs:.56rem;text-align:center}",
                tall: t(".brand{top:1.54rem} .chip{--fs:.54rem} .title{left:.5rem;width:9.8rem;top:2.7rem;height:${th}rem} .tt{--fs:3rem} .rib{top:${rt}rem;height:2.4rem} .rtx{--fs:1.25rem} .until{left:1.4rem;top:13.1rem;width:8rem;--fs:.92rem;padding:.42rem .5rem;border-radius:1rem;background:var(--plate);color:var(--ptxt)}", &[("th", n(th)), ("rt", n(if v.until.is_empty() { 11.6 } else { 10.0 }))]),
                wide: ".brand{left:1rem;top:.9rem} .title{left:1.6rem;top:1.5rem;width:16rem;height:4.7rem} .rib{left:3.6rem;top:6.5rem;width:12rem;height:1.4rem} .until{left:1rem;top:8.35rem;width:17.2rem}".into(),
            }
        }
        "promoOffer" => {
            let k = v.offers.len();
            let pile = if v.shots.len() > 1 {
                format!(r#"<div class="pile">{}</div>"#, v.shots.iter().enumerate().map(|(i, m)| format!(r#"<div class="photo still s{i}">{}</div>"#, h.img("ph", *m))).collect::<String>())
            } else if v.media.is_some() {
                h.photo(v.media, "cur")
            } else {
                String::new()
            };
            let rows: String = v.offers.iter().enumerate().map(|(i, o)| format!(r#"<div class="row"><div class="ck">{CHECK}</div><div class="cell" data-box>{}</div></div>"#, h.text(&format!("优惠{}", i + 1), &format!("x{}", i + 1), o, 3, "", ""))).collect();
            let body = format!(r#"{pile}<div class="slot" data-in="0 fade .2"></div><div class="out"><div class="ticket"><div class="top" data-box>{}</div><div class="cut"></div><div class="rows">{rows}</div></div></div>"#, h.text("活动标题", "tname", &v.title, 2, "big", ""));
            let tall = if !v.shots.is_empty() {
                t(".slot{top:7.05rem} .out{top:7.3rem;height:8.06rem} .ticket{--cut:2.2rem} .top{height:2.2rem} .tname{--fs:1.05rem} .top{padding:.3rem .6rem .1rem} .rows{padding:.3rem .7rem;gap:.2rem} .row{max-height:2.6rem} .cell>div{--fs:${cf}rem}", &[("cf", n(if k < 3 { 1.15 } else if k < 5 { 0.9 } else { 0.74 }))])
            } else {
                t(".slot{top:1.54rem} .out{top:1.79rem;height:13.5rem} .ticket{--cut:3.5rem} .top{height:3.5rem} .tname{--fs:1.45rem} .rows{padding:.5rem .7rem;gap:.36rem} .row{max-height:4rem;gap:.4rem} .ck{width:1.24rem;height:1.24rem} .ck svg{width:.72rem} .cell>div{--fs:${cf}rem}", &[("cf", n(if k < 3 { 1.4 } else if k < 4 { 1.2 } else { 1.0 }))])
            };
            Page {
                bg: Some(r#"<div class="rays"></div>"#.into()),
                body,
                wide: format!(".slot{{left:3.35rem;top:1rem;width:12.5rem}} .out{{left:3.6rem;top:1.25rem;width:12rem;height:7.7rem}} {}", if v.shots.is_empty() { "" } else { ".slot{left:8.55rem;top:1rem;width:10.1rem} .out{left:8.8rem;width:9.6rem}" }),
                css: RAYS.to_string()
                    + " "
                    + &frame_css("deal", v.wide)
                    + &format!(" .pile{{border-radius:.34rem;box-shadow:0 .26rem .7rem rgba(0,0,0,.3);overflow:hidden;{}}}", rect(frame("deal", v.wide)))
                    + " .pile .photo{position:absolute;left:0;top:0;width:100%;height:100%;box-shadow:none} .slot{left:.35rem;top:2.9rem;width:10.1rem;height:.5rem;border-radius:.25rem;background:var(--road);box-shadow:inset 0 .08rem .16rem rgba(0,0,0,.5)} .out{left:.6rem;top:3.15rem;width:9.6rem;height:10.4rem;overflow:hidden}
      .ticket{--cut:2.6rem;position:absolute;inset:0;background:var(--card);color:var(--ci);display:flex;flex-direction:column;border-radius:0 0 .34rem .34rem}
      .top{flex:none;height:2.6rem;padding:.5rem .7rem .2rem;display:flex;align-items:center;justify-content:center} .tname{--fs:.94rem;line-height:1.16;width:100%;text-align:center} .cut{flex:none;margin:0 .6rem;border-top:.05rem dashed color-mix(in srgb,var(--ci) 40%,transparent)}
      .rows{flex:1;min-height:0;display:flex;flex-direction:column;justify-content:center;padding:.4rem .7rem;gap:.3rem} .row{flex:1 1 0;min-height:0;max-height:2.1rem;display:flex;align-items:center;gap:.34rem} .ck{flex:none;width:.9rem;height:.9rem;border-radius:50%;display:grid;place-items:center;background:var(--acc);color:var(--on)} .ck svg{width:.52rem;stroke-dasharray:24} .cell{flex:1;min-width:0;height:100%;display:flex;align-items:center} .cell>div{--fs:.84rem;line-height:1.18;width:100%}",
                tall,
            }
        }
        "promoPrice" => {
            let a = if v.was.is_empty() { 0.0 } else { 0.25 };
            let body = format!(
                r#"{}{}<div class="tagp plate" data-in="{} slam .4">{}<div class="sum">{}</div>{}</div>{}"#,
                if v.media.is_some() { h.photo(v.media, "cur") } else { String::new() },
                if v.was.is_empty() { String::new() } else { format!(r#"<div class="was" data-in="0 up .35">{}<div class="wv">{}<i></i></div></div>"#, h.text("原价的字", "wl", &v.was_label, 1, "", ""), h.text("原价", "wn", &v.was, 1, "", "")) },
                n(a),
                h.text("现价的字", "label", &v.now_label, 1, "", ""),
                h.text("现价", "price", &v.now, 1, "", ""),
                h.text("价格后的字", "unit", &v.price_unit, 1, "", ""),
                h.text("时间", "until", if v.media.is_some() { "" } else { &v.until }, 1, "", &format!(r#"data-in="{} up""#, if v.was.is_empty() { 0.9 } else { 1.1 })),
            );
            let was = !v.was.is_empty();
            let tall = if v.media.is_some() {
                t(".was{top:1.5rem;height:1.9rem;gap:.4rem} .wl{--fs:.9rem} .wn{--fs:1.6rem} .wv{max-width:6.8rem} .tagp{top:${tt}rem;height:${th}rem} .label{--fs:.86rem;top:.5rem} .sum{top:1.4rem;bottom:1.3rem;height:auto} .price{--fs:${pf}rem} .unit{--fs:.8rem;bottom:.42rem}", &[("tt", n(if was { 3.5 } else { 1.8 })), ("th", n(if was { 5.4 } else { 7.1 })), ("pf", n(if was { 3.0 } else { 4.2 }))])
            } else {
                t(".was{top:1.6rem;height:2.3rem;gap:.4rem} .wl{--fs:1.05rem} .wn{--fs:1.9rem} .wv{max-width:6.8rem} .tagp{top:${tt}rem;height:${th}rem} .label{--fs:1.35rem;top:${lt}rem} .sum{top:2.4rem;bottom:2.1rem;height:auto} .price{--fs:4.6rem} .unit{--fs:1.05rem;bottom:${ub}rem} .until{left:1.4rem;top:13.1rem;width:8rem;--fs:.92rem;padding:.42rem .5rem;border-radius:1rem;background:var(--plate);color:var(--ptxt)}", &[
                    ("tt", n(if was { 4.3 } else { 1.8 })),
                    ("th", n(if was { 8.2 } else { 10.7 } + if v.until.is_empty() { 2.6 } else { 0.0 })),
                    ("lt", n(if v.until.is_empty() { 1.4 } else { 0.8 })),
                    ("ub", n(if v.until.is_empty() { 1.3 } else { 0.7 })),
                ])
            };
            Page {
                bg: Some(format!(r#"<div class="rays"></div>{}"#, deco(1))),
                body,
                css: RAYS.to_string()
                    + " .was{left:.6rem;top:3.1rem;width:9.6rem;height:1.6rem;display:flex;justify-content:center;align-items:center;gap:.3rem} .wl{--fs:.72rem;flex:none} .wv{position:relative;max-width:6.4rem;display:flex} .wn{--fs:1.2rem;max-width:100%} .wv i{position:absolute;left:-4%;top:48%;width:108%;height:.11rem;background:currentColor;transform-origin:0 50%;rotate:-5deg}
      .tagp{left:.5rem;top:5.3rem;width:9.8rem;height:6rem;border-radius:.5rem;box-shadow:inset 0 0 0 .12rem var(--plate),inset 0 0 0 .19rem var(--ptxt),0 .4rem 1rem rgba(0,0,0,.34)} .tagp>*{position:absolute} .label{left:1.1rem;right:1.1rem;top:.55rem;--fs:.82rem;text-align:center;letter-spacing:.08em}
      .sum{left:.5rem;right:.5rem;top:1.7rem;height:3.2rem;display:flex;justify-content:center;align-items:center} .price{--fs:3rem;line-height:1;white-space:nowrap;-webkit-text-stroke:.022em currentColor} .price{max-width:100%} .unit{left:1.1rem;right:1.1rem;bottom:.5rem;--fs:.6rem;text-align:center}
      .until{left:.6rem;top:11.9rem;width:9.6rem;--fs:.68rem;text-align:center} "
                    + &if v.media.is_some() { frame_css("cost", v.wide) } else { String::new() },
                tall,
                wide: format!(".was{{left:3rem;top:.5rem;width:13.2rem}} .tagp{{left:4.7rem;top:2.1rem}} .until{{left:1rem;top:8.3rem;width:17.2rem}} {}", if v.media.is_some() { ".was{left:.8rem;width:9.6rem} .tagp{left:.8rem;width:9.6rem}" } else { "" }),
            }
        }
        "promoEnd" => {
            let top = if !v.deadline.is_empty() {
                format!(r#"<div class="cal" data-in="0 pop .4"><div class="calt">{}</div><div class="calb" data-box>{}</div></div>"#, h.text("日期前的字", "dl", &v.deadline_label, 1, "", ""), h.text("截止日期", "dd", &v.deadline, 2, "big", ""))
            } else {
                format!(r#"<div class="tb" data-box>{}</div>"#, h.text("活动标题", "ttl", &v.title, 3, "big", r#"data-in="0 wipe .4""#))
            };
            let body = format!(
                r#"{top}{}<div class="foot">{}{}{}</div>"#,
                if v.button.is_empty() { String::new() } else { format!(r#"<div class="rip"></div><div class="btn" data-in="0.15 pop .45">{}</div>"#, h.text("按钮文字", "bt", &v.button, 1, "", "")) },
                h.text("店名", "brand2", &v.brand, 1, "big", r#"data-in="0.1 up .4""#),
                if v.phone.is_empty() { String::new() } else { format!(r#"<div class="tel" data-in="0.3 up">{PHONE}{}</div>"#, h.text("电话", "phone", &v.phone, 1, "", "")) },
                h.text("地址", "addr", &v.address, 2, "", r#"data-in="0.45 up""#),
            );
            Page {
                bg: Some(format!(r#"<div class="rays"></div>{}"#, deco(2))),
                body,
                css: RAYS.to_string()
                    + " .cal{left:1.6rem;top:2.6rem;width:7.6rem;height:4.4rem;border-radius:.34rem;overflow:hidden;background:var(--card);color:var(--ci);box-shadow:0 .3rem .8rem rgba(0,0,0,.25);display:flex;flex-direction:column} .calt{flex:none;height:1.35rem;background:var(--road);color:#fff;display:flex;align-items:center;justify-content:center;padding:0 .5rem} .dl{--fs:.66rem;letter-spacing:.06em;max-width:100%} .calb{flex:1;min-height:0;display:flex;align-items:center;justify-content:center;padding:.1rem .4rem} .dd{--fs:1.3rem;line-height:1.14;width:100%;text-align:center}
      .tb{left:.6rem;top:2.6rem;width:9.6rem} .ttl{width:100%;--fs:1.5rem;line-height:1.16;text-align:center}
      .btn{left:1.2rem;top:7.8rem;width:8.4rem;height:1.9rem;border-radius:.95rem;background:var(--acc);color:var(--on);box-shadow:0 .24rem .6rem rgba(0,0,0,.28);display:flex;align-items:center;justify-content:center;padding:0 .6rem} .bt{--fs:.96rem;width:100%;text-align:center} .rip{left:1.2rem;top:7.8rem;width:8.4rem;height:1.9rem;border-radius:.95rem;border:.07rem solid var(--acc);opacity:0}
      .foot{left:.6rem;top:10.3rem;width:9.6rem;display:flex;flex-direction:column;align-items:center;gap:.3rem;text-align:center} .brand2{--fs:.9rem;width:100%} .tel{display:flex;align-items:center;justify-content:center;gap:.24rem;max-width:100%} .tel svg{width:.62rem;height:.62rem;flex:none} .phone{--fs:.86rem;min-width:0} .addr{--fs:.44rem;line-height:1.35;width:100%}",
                tall: end_tall(v),
                wide: ".cal{left:1.4rem;top:2rem;width:7.4rem;height:5.2rem} .tb{left:1rem;top:3.2rem;width:8rem} .btn,.rip{left:10rem;top:2.2rem;width:7.8rem} .foot{left:9.6rem;top:4.9rem;width:8.6rem}".into(),
            }
        }
        "talkTitle" => Page {
            bg: None,
            body: format!(
                r#"<div id="sh" data-in="0 fade .3" data-out=".35 fade"></div><div class="box"><div class="ln l1" data-in="0.1 wipe .5" data-out=".4 wipe">{}</div>{}</div>"#,
                h.text("大标题", "t1", &v.title, 2, "big", "data-hug"),
                if v.sub.is_empty() { String::new() } else { format!(r#"<div class="ln l2" data-in="0.4 wipe .5" data-out=".34 wipe">{}</div>"#, h.text("副标题", "t2", &v.sub, 2, "", "data-hug")) }
            ),
            css: "#sh{left:-5rem;right:-5rem;top:6rem;height:9rem;background:linear-gradient(transparent,rgba(0,0,0,.45) 45%,rgba(0,0,0,.45) 70%,transparent)}
      .box{left:.6rem;bottom:5.8rem;width:8.9rem;display:flex;flex-direction:column;align-items:flex-start;gap:.16rem} .ln{max-width:100%;padding:.1rem .34rem .14rem;border-radius:.14rem} .t1{--fs:1.42rem;line-height:1.16;max-width:100%} .l1{background:var(--acc);color:var(--on)} .l2{background:var(--plate);color:var(--ptxt)} .t2{--fs:1.06rem;line-height:1.18;max-width:100%}".into(),
            wide: "#sh{top:3.4rem;height:8.4rem;background:linear-gradient(transparent,rgba(0,0,0,.55))} .box{left:1rem;bottom:2.2rem;width:15rem}".into(),
            ..Default::default()
        },
        "talkName" => Page {
            bg: None,
            body: format!(r#"<div class="nm"><i class="bar"></i><div class="np" data-in="0.2 wipe .5" data-out=".4 wipe">{}{}</div></div>"#, h.text("姓名", "pn", &v.person, 1, "big", ""), h.text("身份", "pr", &v.role, 1, "", "")),
            css: ".nm{left:.6rem;top:10.9rem;max-width:8.6rem;display:flex} .bar{flex:none;width:.16rem;background:var(--acc);border-radius:.08rem;transform-origin:50% 100%} .np{min-width:0;background:var(--plate);color:var(--ptxt);padding:.22rem .5rem .26rem .36rem;margin-left:.1rem;border-radius:.1rem .2rem .2rem .1rem} .pn{--fs:.86rem;line-height:1.2;max-width:100%} .pr{--fs:.46rem;line-height:1.35;max-width:100%;opacity:.86}".into(),
            wide: ".nm{left:1rem;top:6.9rem}".into(),
            ..Default::default()
        },
        "talkKey" => Page {
            bg: None,
            body: format!(
                r#"<div class="kc"><div class="kp" data-in="0 pop .42" data-out=".3 up"><i class="un"></i>{}</div>{}</div>"#,
                h.text("关键词", "kw", &v.text, 2, "big", "data-hug"),
                if v.sub.is_empty() { String::new() } else { format!(r#"<div class="sb" data-in="0.3 wipe .4" data-out=".3 up">{}</div>"#, h.text("小字说明", "ks", &v.sub, 2, "", "data-hug")) }
            ),
            css: t(".kc{left:.6rem;top:9.5rem;width:8.8rem;display:flex;flex-direction:column;align-items:${al}} .kp{max-width:100%;background:var(--plate);color:var(--ptxt);padding:.2rem .46rem .3rem;border-radius:.2rem;box-shadow:0 .2rem .5rem rgba(0,0,0,.25);position:relative} .kw{--fs:1.3rem;line-height:1.16;max-width:100%} .un{position:absolute;left:.46rem;right:.46rem;bottom:.2rem;height:.3rem;background:color-mix(in srgb,var(--acc) 90%,transparent);transform-origin:0 50%}
      .sb{max-width:100%;margin-top:.12rem;background:var(--acc);color:var(--on);padding:.1rem .36rem .12rem;border-radius:.14rem} .ks{--fs:.54rem;line-height:1.3;max-width:100%}", &[("al", if v.right { "flex-end".into() } else { "flex-start".into() })]),
            wide: format!(".kc{{left:{};top:5.5rem}}", if v.right { "9.4rem" } else { "1rem" }),
            ..Default::default()
        },
        "talkBar" => {
            let bars: String = v.segs.iter().enumerate().map(|(i, s)| format!(r#"<i class="seg s{i}" style="flex:{} 1 0"></i>"#, n(s[1] - s[0]))).collect();
            let chs: String = v.names.iter().enumerate().filter(|(_, nm)| !nm.is_empty()).map(|(i, nm)| format!(r#"<div class="ch c{i}">{}</div>"#, h.text(&format!("章节{}", i + 1), &format!("c{}", i + 1), nm, 1, "", ""))).collect();
            Page {
                bg: None,
                body: format!(r#"<div class="bars">{bars}</div>{chs}"#),
                css: ".bars{left:.6rem;top:1.5rem;width:9.6rem;display:flex;gap:.12rem} .bars i{height:.14rem;transform:skewX(-28deg);background:rgba(255,255,255,.6);box-shadow:0 .02rem .1rem rgba(0,0,0,.4)} .ch{left:.6rem;top:1.78rem;max-width:9.6rem;padding:.08rem .28rem .1rem;border-radius:.12rem;background:var(--plate);color:var(--ptxt)} .ch>div{--fs:.42rem;max-width:100%}".into(),
                wide: ".bars{left:1rem;top:.45rem;width:17.2rem} .ch{left:1rem;top:.72rem}".into(),
                ..Default::default()
            }
        }
        _ => Page { bg: Some(String::new()), ..Default::default() },
    };
    if goods {
        let g = goods_css(kind, v);
        p.tall += &g;
        p.wide += &g;
    }
    p
}

pub fn html(p: &Page, theme: &[(&str, &str)], length: f32, goods: bool, wide: bool) -> String {
    let mut vars = String::from("--__concrete:1;");
    for (k, v) in theme {
        let _ = write!(vars, "{k}:{v};");
    }
    let _ = write!(vars, "--clip-length:{length}s;");
    let road = if goods {
        r#"<div id="road" class="road" style="visibility:visible;background:var(--acc);border:solid var(--plate);border-width:0 2.4rem"><i style="top:0;height:100%;width:.5rem;right:auto;left:1rem;background:var(--on)"></i><i style="top:0;height:100%;width:.5rem;left:auto;right:1rem;background:var(--on)"></i></div>"#
    } else {
        r#"<div id="road" class="road" style="visibility:visible"><i style="top:31%"></i><i style="top:66%"></i></div>"#
    };
    format!(
        "<!doctype html><html><head><style>:root{{{vars}}}\n{KIT_CSS}\n{}\n{}</style></head><body>{}<div id=\"cam\" class=\"cam\">{}</div>{road}</body></html>",
        p.css,
        if wide { &p.wide } else { &p.tall },
        p.bg.as_ref().map(|b| format!("<div id=\"bg\">{b}</div>")).unwrap_or_default(),
        p.body
    )
}
