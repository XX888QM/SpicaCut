
use super::{ns_attr, rels, resolve};
use crate::session::{io_err, oops};
use base64::Engine as _;
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use yunxin_core::Result;
use yunxin_render_text::{style::Run, Align, Drawn, Fit, Paint, Rgba, TextEngine, TextStyle};

pub(super) type Zip = zip::ZipArchive<std::fs::File>;
pub(super) const MISSING: &str = "没带过来.txt";
const MAX_XML: u64 = 16 << 20;
pub(super) const MAX_MEDIA: u64 = 64 << 20;
const MAX_SLIDE_IMG_BYTES: usize = 64 << 20;
pub(super) const MAX_PX: u64 = 64_000_000;
const MAX_DEPTH: usize = 32;
const MAX_INK: f64 = 8.0;
const PT: f64 = 12_700.0;

type Rels = HashMap<String, String>;
type N<'d> = Node<'d, 'd>;

pub(super) fn bytes(z: &mut Zip, name: &str, max: u64) -> Result<Vec<u8>> {
    let f = z.by_name(name).map_err(|_| oops(format!("PPT 里少了 {name}")))?;
    let big = || oops(format!("PPT 里的 {name} 太大（超过 {} MB）", max >> 20));
    if f.size() > max {
        return Err(big());
    }
    let mut v = Vec::new();
    f.take(max + 1).read_to_end(&mut v).map_err(|e| io_err(format!("读不了 PPT 里的 {name}"), e))?;
    if v.len() as u64 > max {
        return Err(big());
    }
    Ok(v)
}

pub(super) fn text(z: &mut Zip, name: &str) -> Result<String> {
    String::from_utf8(bytes(z, name, MAX_XML)?).map_err(|_| oops(format!("读不了 PPT 里的 {name}（不是 UTF-8）")))
}

struct Part {
    xml: String,
    rels: Rels,
    up: Option<String>,
}

fn part(z: &mut Zip, path: Option<&str>, up: &str) -> Result<Option<Part>> {
    let Some(path) = path.filter(|p| z.index_for_name(p).is_some()) else { return Ok(None) };
    let xml = text(z, path)?;
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let rp = format!("{dir}/_rels/{name}.rels");
    let rx = if z.index_for_name(&rp).is_some() { text(z, &rp)? } else { String::new() };
    let map = if rx.is_empty() { Rels::new() } else { rels(&rx, dir)? };
    let up = Document::parse(&rx).ok().and_then(|d| {
        d.descendants()
            .filter(|n| n.has_tag_name("Relationship") && n.attribute("TargetMode") != Some("External"))
            .find(|n| n.attribute("Type").is_some_and(|t| t.ends_with(up)))
            .and_then(|n| n.attribute("Target"))
            .map(|t| resolve(dir, t))
    });
    Ok(Some(Part { xml, rels: map, up }))
}

fn kid<'d>(n: N<'d>, name: &str) -> Option<N<'d>> {
    n.children().find(|c| c.has_tag_name(name))
}
fn at<'d>(n: N<'d>, path: &[&str]) -> Option<N<'d>> {
    path.iter().try_fold(n, |n, k| kid(n, k))
}
fn num(n: N, k: &str) -> Option<f64> {
    n.attribute(k)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}
pub(super) fn yes(n: N, k: &str) -> Option<bool> {
    match n.attribute(k)?.trim() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}
fn hex(s: &str) -> Option<[u8; 3]> {
    let v = u32::from_str_radix(s.get(..6)?, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}
fn hexs(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0[0], c.0[1], c.0[2])
}
fn color_attr(attr: &str, c: Rgba) -> String {
    format!(r#"{attr}="{}" {attr}-opacity="{:.3}""#, hexs(c), c.0[3] as f64 / 255.0)
}

fn lum([r, g, b]: [f64; 3], m: f64, o: f64) -> [f64; 3] {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    let s = if d == 0.0 { 0.0 } else { (d / (1.0 - (2.0 * l - 1.0).abs())).min(1.0) };
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let l = (l * m + o).clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m0 = l - c / 2.0;
    [r + m0, g + m0, b + m0]
}

#[derive(Clone)]
enum Fill {
    None,
    Solid(Rgba),
    Grad(Vec<(f64, Rgba)>, Option<f64>),
    Pic(Option<String>, [f64; 4]),
}

fn crop(blip_fill: N) -> [f64; 4] {
    let r = kid(blip_fill, "srcRect");
    ["l", "t", "r", "b"].map(|k| r.and_then(|r| num(r, k)).unwrap_or(0.0) / 100_000.0)
}

struct Look {
    colors: HashMap<String, [u8; 3]>,
    map: HashMap<String, String>,
    fonts: [[String; 3]; 2],
    ph: std::cell::Cell<Option<[u8; 3]>>,
}

impl Look {
    fn new(theme: Option<&Document>, master: Option<&Document>) -> Look {
        let map = [("bg1", "lt1"), ("tx1", "dk1"), ("bg2", "lt2"), ("tx2", "dk2")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let mut look = Look { colors: HashMap::new(), map, fonts: Default::default(), ph: Default::default() };
        if let Some(t) = theme {
            if let Some(s) = t.descendants().find(|n| n.has_tag_name("clrScheme")) {
                for c in s.children().filter(|c| c.is_element()) {
                    let v = c.first_element_child().and_then(|x| hex(x.attribute(if x.has_tag_name("sysClr") { "lastClr" } else { "val" })?));
                    if let Some(v) = v {
                        look.colors.insert(c.tag_name().name().to_string(), v);
                    }
                }
            }
            for (i, k) in ["majorFont", "minorFont"].into_iter().enumerate() {
                if let Some(f) = t.descendants().find(|n| n.has_tag_name(k)) {
                    let face = |n: Option<N>| n.and_then(|n| n.attribute("typeface")).unwrap_or_default().to_string();
                    look.fonts[i] = [face(kid(f, "latin")), face(kid(f, "ea")), face(f.children().find(|c| c.has_tag_name("font") && c.attribute("script") == Some("Hans")))];
                }
            }
        }
        if let Some(m) = master.and_then(|d| d.descendants().find(|n| n.has_tag_name("clrMap"))) {
            look.map.extend(m.attributes().map(|a| (a.name().to_string(), a.value().to_string())));
        }
        look
    }

    fn scheme(&self, k: &str) -> Option<[u8; 3]> {
        self.colors.get(self.map.get(k).map_or(k, String::as_str)).copied()
    }

    fn color(&self, n: N) -> Option<Rgba> {
        let v = |k| n.attribute(k);
        let base = match n.tag_name().name() {
            "srgbClr" => hex(v("val")?)?,
            "sysClr" => hex(v("lastClr").unwrap_or(if v("val") == Some("window") { "FFFFFF" } else { "000000" }))?,
            "schemeClr" => match v("val")? {
                "phClr" => self.ph.get()?,
                k => self.scheme(k)?,
            },
            "prstClr" => match v("val")? {
                "white" => [255; 3],
                "red" => [255, 0, 0],
                "green" => [0, 128, 0],
                "blue" => [0, 0, 255],
                "yellow" => [255, 255, 0],
                "gray" | "grey" => [128; 3],
                _ => [0; 3],
            },
            _ => return None,
        };
        let mut c = base.map(|x| x as f64 / 255.0);
        let (mut lm, mut lo, mut a) = (1.0, 0.0, 1.0);
        for m in n.children().filter(|m| m.is_element()) {
            let k = num(m, "val").unwrap_or(100_000.0) / 100_000.0;
            match m.tag_name().name() {
                "lumMod" => lm *= k,
                "lumOff" => lo += k,
                "shade" => c = c.map(|x| x * k),
                "tint" => c = c.map(|x| x * k + 1.0 - k),
                "alpha" => a = k,
                _ => {}
            }
        }
        if lm != 1.0 || lo != 0.0 {
            c = lum(c, lm, lo);
        }
        let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        Some(Rgba([b(c[0]), b(c[1]), b(c[2]), b(a)]))
    }

    fn first(&self, holder: N) -> Option<Rgba> {
        holder.children().filter(|c| c.is_element()).find_map(|c| self.color(c))
    }

    fn fill(&self, holder: N) -> Option<Fill> {
        holder.children().find_map(|c| self.fill_of(c))
    }

    fn fill_of(&self, c: N) -> Option<Fill> {
        Some(match c.tag_name().name() {
            "noFill" | "grpFill" => Fill::None,
            "solidFill" => self.first(c).map_or(Fill::None, Fill::Solid),
            "pattFill" => kid(c, "fgClr").and_then(|f| self.first(f)).map_or(Fill::None, Fill::Solid),
            "gradFill" => {
                let mut stops: Vec<(f64, Rgba)> = c.descendants().filter(|g| g.has_tag_name("gs")).filter_map(|g| Some((num(g, "pos")? / 100_000.0, self.first(g)?))).collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                if stops.is_empty() {
                    Fill::None
                } else {
                    Fill::Grad(stops, kid(c, "lin").map(|l| num(l, "ang").unwrap_or(0.0) / 60_000.0))
                }
            }
            "blipFill" => Fill::Pic(kid(c, "blip").and_then(|b| ns_attr(b, "embed")).map(String::from), crop(c)),
            _ => return None,
        })
    }

    fn font(&self, name: &str) -> String {
        match name {
            "+mj-lt" => self.fonts[0][0].clone(),
            "+mj-ea" => self.fonts[0][1].clone(),
            "+mn-lt" => self.fonts[1][0].clone(),
            "+mn-ea" => self.fonts[1][1].clone(),
            n if n.starts_with('+') => String::new(),
            n => n.to_string(),
        }
    }

    fn families(&self, rp: &RunP) -> Vec<String> {
        let major = rp.latin.starts_with("+mj") || rp.ea.starts_with("+mj");
        let mut v: Vec<String> = Vec::new();
        for f in [self.font(&rp.latin), self.font(&rp.ea), self.fonts[usize::from(!major)][2].clone()] {
            if !f.is_empty() && !v.contains(&f) {
                v.push(f);
            }
        }
        v
    }
}

#[derive(Clone, PartialEq)]
struct RunP {
    sz: f64,
    b: bool,
    i: bool,
    u: bool,
    color: Rgba,
    latin: String,
    ea: String,
}

impl RunP {
    fn apply(&mut self, n: N, look: &Look) {
        if let Some(v) = num(n, "sz") {
            self.sz = v.clamp(100.0, 400_000.0);
        }
        if let Some(v) = yes(n, "b") {
            self.b = v;
        }
        if let Some(v) = yes(n, "i") {
            self.i = v;
        }
        if let Some(v) = n.attribute("u") {
            self.u = v != "none";
        }
        match look.fill(n) {
            Some(Fill::Solid(c)) => self.color = c,
            Some(Fill::Grad(g, _)) => self.color = g[0].1,
            _ => {}
        }
        if let Some(t) = kid(n, "latin").and_then(|x| x.attribute("typeface")) {
            self.latin = t.into();
        }
        if let Some(t) = kid(n, "ea").and_then(|x| x.attribute("typeface")) {
            self.ea = t.into();
        }
    }
}

#[derive(Clone)]
enum Bu {
    None,
    Char(String),
    Num(String, u32),
}

#[derive(Clone)]
struct Para {
    algn: Align,
    mar_l: f64,
    indent: f64,
    ln: (bool, f64),
    bef: (bool, f64),
    aft: (bool, f64),
    bu: Bu,
    bu_font: Option<String>,
    bu_color: Option<Rgba>,
    bu_size: f64,
    run: RunP,
}

impl Para {
    fn new(look: &Look) -> Para {
        let tx1 = look.scheme("tx1").map_or(Rgba::BLACK, |c| Rgba([c[0], c[1], c[2], 255]));
        let run = RunP { sz: 1800.0, b: false, i: false, u: false, color: tx1, latin: "+mn-lt".into(), ea: "+mn-ea".into() };
        Para { algn: Align::Left, mar_l: 0.0, indent: 0.0, ln: (false, 1.0), bef: (true, 0.0), aft: (true, 0.0), bu: Bu::None, bu_font: None, bu_color: None, bu_size: 1.0, run }
    }

    fn apply(&mut self, n: N, look: &Look) {
        if let Some(a) = n.attribute("algn") {
            self.algn = match a {
                "ctr" => Align::Center,
                "r" => Align::Right,
                _ => Align::Left,
            };
        }
        if let Some(v) = num(n, "marL") {
            self.mar_l = v;
        }
        if let Some(v) = num(n, "indent") {
            self.indent = v;
        }
        let spc = |c: N| kid(c, "spcPts").and_then(|p| num(p, "val")).map(|v| (true, v)).or_else(|| kid(c, "spcPct").and_then(|p| num(p, "val")).map(|v| (false, v / 100_000.0)));
        for c in n.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "lnSpc" => self.ln = spc(c).unwrap_or(self.ln),
                "spcBef" => self.bef = spc(c).unwrap_or(self.bef),
                "spcAft" => self.aft = spc(c).unwrap_or(self.aft),
                "buNone" => self.bu = Bu::None,
                "buChar" => self.bu = Bu::Char(c.attribute("char").unwrap_or("•").into()),
                "buAutoNum" => self.bu = Bu::Num(c.attribute("type").unwrap_or("arabicPeriod").into(), num(c, "startAt").unwrap_or(1.0).clamp(1.0, 3999.0) as u32),
                "buBlip" => self.bu = Bu::Char("•".into()),
                "buFont" => self.bu_font = c.attribute("typeface").map(String::from),
                "buFontTx" => self.bu_font = None,
                "buClr" => self.bu_color = look.first(c),
                "buClrTx" => self.bu_color = None,
                "buSzPct" => self.bu_size = num(c, "val").map_or(1.0, |v| (v / 100_000.0).clamp(0.25, 4.0)),
                "buSzTx" => self.bu_size = 1.0,
                "defRPr" => self.run.apply(c, look),
                _ => {}
            }
        }
    }
}

fn is_symbol(f: &str) -> bool {
    let f = f.to_ascii_lowercase();
    f.contains("wingdings") || f.contains("symbol") || f.contains("webdings")
}

fn symbol(c: &str, font: Option<&str>) -> String {
    if !font.is_some_and(is_symbol) {
        return c.to_string();
    }
    match c {
        "l" => "●",
        "n" | "§" => "■",
        "q" => "❑",
        "v" => "❖",
        "Ø" => "➢",
        "ü" => "✓",
        _ => "•",
    }
    .into()
}

fn number(ty: &str, n: u32) -> String {
    let n = n.clamp(1, 3999);
    let roman = || {
        let (mut v, mut s) = (n, String::new());
        for (k, r) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
            while v >= k {
                s += r;
                v -= k;
            }
        }
        s
    };
    let alpha = || char::from(b'A' + ((n - 1) % 26) as u8).to_string().repeat(((n - 1) / 26 + 1) as usize);
    let core = if ty.starts_with("alphaLc") {
        alpha().to_lowercase()
    } else if ty.starts_with("alphaUc") {
        alpha()
    } else if ty.starts_with("romanLc") {
        roman().to_lowercase()
    } else if ty.starts_with("romanUc") {
        roman()
    } else {
        n.to_string()
    };
    if ty.ends_with("ParenBoth") {
        format!("({core})")
    } else if ty.ends_with("ParenR") {
        format!("{core})")
    } else if ty.ends_with("Plain") {
        core
    } else {
        format!("{core}.")
    }
}

fn sniff(b: &[u8]) -> Option<(&'static str, u32, u32)> {
    let be32 = |i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let le16 = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as u32);
    let le24 = |i: usize| Some(u32::from_le_bytes([*b.get(i)?, *b.get(i + 1)?, *b.get(i + 2)?, 0]));
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(("image/png", be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        return Some(("image/gif", le16(6)?, le16(8)?));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return match b.get(12..16)? {
            b"VP8 " => Some(("image/webp", le16(26)? & 0x3fff, le16(28)? & 0x3fff)),
            b"VP8L" => {
                let v = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
                Some(("image/webp", (v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1))
            }
            b"VP8X" => Some(("image/webp", le24(24)? + 1, le24(27)? + 1)),
            _ => None,
        };
    }
    if b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xff {
                return None;
            }
            let m = b[i + 1];
            if m == 0xff {
                i += 1;
                continue;
            }
            if (0xc0..=0xcf).contains(&m) && ![0xc4, 0xc8, 0xcc].contains(&m) {
                return Some(("image/jpeg", u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32, u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32));
            }
            i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        }
    }
    None
}

pub(super) fn fits(mime: &str, w: u32, h: u32) -> bool {
    let px = w as u64 * h as u64;
    px > 0
        && px <= MAX_PX
        && match mime {
            "image/png" => px * 4 <= 64 << 20,
            "image/gif" => px * 4 <= 50_000_000,
            _ => w.max(h) <= 16_384,
        }
}

#[derive(Clone, Copy)]
struct Xf {
    sx: f64,
    sy: f64,
    tx: f64,
    ty: f64,
}

struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rot: f64,
    fh: bool,
    fv: bool,
}

fn frame(x: N) -> Option<Frame> {
    let (off, ext) = (kid(x, "off")?, kid(x, "ext")?);
    let rot = num(x, "rot").unwrap_or(0.0) / 60_000.0;
    Some(Frame { x: num(off, "x")?, y: num(off, "y")?, w: num(ext, "cx")?.max(0.0), h: num(ext, "cy")?.max(0.0), rot, fh: yes(x, "flipH") == Some(true), fv: yes(x, "flipV") == Some(true) })
}

impl Xf {
    fn rect(&self, f: &Frame) -> [f64; 4] {
        [f.x * self.sx + self.tx, f.y * self.sy + self.ty, f.w * self.sx, f.h * self.sy]
    }
    fn inside(&self, g: N, f: &Frame) -> Xf {
        let (co, ce) = (kid(g, "chOff"), kid(g, "chExt"));
        let (cx, cy) = (co.and_then(|c| num(c, "x")).unwrap_or(f.x), co.and_then(|c| num(c, "y")).unwrap_or(f.y));
        let k = |ext: f64, ch: Option<f64>| ch.filter(|c| *c > 0.0).map_or(1.0, |c| ext / c);
        let (kx, ky) = (k(f.w, ce.and_then(|c| num(c, "cx"))), k(f.h, ce.and_then(|c| num(c, "cy"))));
        Xf { sx: self.sx * kx, sy: self.sy * ky, tx: self.tx + self.sx * (f.x - cx * kx), ty: self.ty + self.sy * (f.y - cy * ky) }
    }
    fn scale(&self) -> f64 {
        (self.sx.abs() + self.sy.abs()) / 2.0
    }
}

fn turn([x, y, w, h]: [f64; 4], rot: f64, fh: bool, fv: bool) -> String {
    if rot == 0.0 && !fh && !fv {
        return String::new();
    }
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    format!(r#" transform="translate({cx:.2} {cy:.2}) rotate({rot:.3}) scale({} {}) translate({:.2} {:.2})""#, if fh { -1 } else { 1 }, if fv { -1 } else { 1 }, -cx, -cy)
}

fn geom(prst: &str, adj: Option<f64>, [x, y, w, h]: [f64; 4], fh: bool, fv: bool) -> Option<String> {
    Some(match prst {
        "rect" => format!(r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}""#),
        "roundRect" => format!(r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" rx="{:.2}""#, adj.unwrap_or(16_667.0).clamp(0.0, 50_000.0) / 100_000.0 * w.min(h)),
        "ellipse" => format!(r#"<ellipse cx="{:.2}" cy="{:.2}" rx="{:.2}" ry="{:.2}""#, x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0),
        "line" | "straightConnector1" => {
            let (x1, x2) = if fh { (x + w, x) } else { (x, x + w) };
            let (y1, y2) = if fv { (y + h, y) } else { (y, y + h) };
            format!(r#"<line x1="{x1:.2}" y1="{y1:.2}" x2="{x2:.2}" y2="{y2:.2}""#)
        }
        _ => return None,
    })
}

pub(super) fn hidden(n: N) -> bool {
    n.children().find(|c| c.tag_name().name().starts_with("nv")).and_then(|nv| kid(nv, "cNvPr")).and_then(|c| yes(c, "hidden")) == Some(true)
}

fn ph_of(n: N) -> Option<N> {
    n.children().find(|c| c.tag_name().name().starts_with("nv")).and_then(|nv| at(nv, &["nvPr", "ph"]))
}

fn has_words(tx: N) -> bool {
    tx.descendants().any(|t| t.has_tag_name("t") && t.text().is_some_and(|s| !s.trim().is_empty()))
}

fn kind(ty: &str) -> &'static str {
    match ty {
        "title" | "ctrTitle" => "titleStyle",
        "dt" | "ftr" | "sldNum" | "hdr" => "otherStyle",
        _ => "bodyStyle",
    }
}

fn find_ph<'d>(d: &'d Document<'d>, ty: &str, idx: Option<&str>) -> Option<N<'d>> {
    let tree = d.descendants().find(|n| n.has_tag_name("spTree"))?;
    let all: Vec<(N<'d>, &str, Option<&str>)> = tree
        .descendants()
        .filter(|n| n.has_tag_name("sp"))
        .filter_map(|n| {
            let p = ph_of(n)?;
            Some((n, p.attribute("type").unwrap_or("obj"), p.attribute("idx")))
        })
        .collect();
    idx.and_then(|i| all.iter().find(|a| a.2 == Some(i)))
        .or_else(|| all.iter().find(|a| a.1 == ty))
        .or_else(|| all.iter().find(|a| kind(a.1) == kind(ty)))
        .map(|a| a.0)
}

fn sp_tree<'d>(d: &'d Document<'d>) -> Option<N<'d>> {
    d.descendants().find(|n| n.has_tag_name("spTree"))
}

fn shows_master(d: &Document) -> bool {
    yes(d.root_element(), "showMasterSp") != Some(false)
}

fn put(svg: &mut String, d: &Drawn, left: f64, top: f64) {
    let Ok(png) = d.image.encode_png() else { return };
    let (x, y) = (left + d.size.0 as f64 / 2.0 - d.anchor.0 as f64, top + d.size.1 as f64 / 2.0 - d.anchor.1 as f64);
    let _ = write!(svg, r#"<image x="{x:.2}" y="{y:.2}" width="{}" height="{}" xlink:href="data:image/png;base64,{}"/>"#, d.image.width(), d.image.height(), base64::engine::general_purpose::STANDARD.encode(png));
}

#[derive(Default)]
struct Out {
    defs: String,
    body: String,
    n: usize,
    own: usize,
    own_lost: bool,
    lost: Vec<String>,
    bad: Option<String>,
    dry: bool,
    ink: f64,
    img_bytes: usize,
}

impl Out {
    fn id(&mut self) -> usize {
        self.n += 1;
        self.n
    }
    fn lose(&mut self, what: impl Into<String>, own: bool) {
        let w = what.into();
        self.own_lost |= own;
        if !self.lost.contains(&w) {
            self.lost.push(w);
        }
    }
}

struct Laid {
    text: Option<Drawn>,
    bullet: Option<(Drawn, f64)>,
    x: f64,
    w: f64,
    h: f64,
    bef: f64,
    aft: f64,
    align: Align,
}

struct Images {
    tools: yunxin_media::Tools,
    dir: PathBuf,
    checked: HashMap<String, bool>,
}

impl Images {
    fn valid(&mut self, path: &str, mime: &str, data: &[u8]) -> Result<bool> {
        if let Some(&ok) = self.checked.get(path) {
            return Ok(ok);
        }
        let ok = if mime == "image/png" {
            yunxin_render_text::Pixmap::decode_png(data).is_ok()
        } else {
            let file = self.dir.join(".inline").with_extension(mime.trim_start_matches("image/"));
            std::fs::write(&file, data).map_err(|e| io_err("存不了待校验的图片", e))?;
            let ok = super::decode_image(&self.tools, &file).is_ok();
            std::fs::remove_file(&file).map_err(|e| io_err("清理不了待校验的图片", e))?;
            ok
        };
        self.checked.insert(path.into(), ok);
        Ok(ok)
    }
}

struct Painter<'d> {
    z: &'d mut Zip,
    images: &'d mut Images,
    text: &'d mut Option<TextEngine>,
    font_dirs: &'d [PathBuf],
    look: Look,
    defaults: Option<N<'d>>,
    styles: Option<N<'d>>,
    layout: Option<(&'d Document<'d>, &'d Rels)>,
    master: Option<(&'d Document<'d>, &'d Rels)>,
    fmt: Option<N<'d>>,
    theme_rels: Option<&'d Rels>,
    page: [f64; 2],
    out: Out,
}

impl<'d> Painter<'d> {
    fn theme_fill(&mut self, r: N) -> Option<(Fill, Option<&'d Rels>)> {
        let idx = num(r, "idx").unwrap_or(0.0).max(0.0) as usize;
        if idx == 0 || idx == 1000 {
            return Some((Fill::None, None));
        }
        let c = self.look.first(r);
        let (list, i) = if idx > 1000 { ("bgFillStyleLst", idx - 1001) } else { ("fillStyleLst", idx - 1) };
        let Some(entry) = self.fmt.and_then(|f| kid(f, list)).and_then(|l| l.children().filter(|e| e.is_element()).nth(i)) else {
            self.out.lose("主题里的填充样式（按纯色画了）", false);
            return c.map(|c| (Fill::Solid(c), None));
        };
        self.look.ph.set(c.map(|c| [c.0[0], c.0[1], c.0[2]]));
        let f = self.look.fill_of(entry);
        self.look.ph.set(None);
        Some((f?, self.theme_rels))
    }

    fn paint(&mut self, f: &Fill) -> String {
        match f {
            Fill::Solid(c) => color_attr("fill", *c),
            Fill::Grad(stops, ang) => {
                let id = self.out.id();
                let (tag, geo) = match ang {
                    Some(a) => {
                        let (dx, dy) = (a.to_radians().cos() / 2.0, a.to_radians().sin() / 2.0);
                        ("linearGradient", format!(r#"x1="{:.4}" y1="{:.4}" x2="{:.4}" y2="{:.4}""#, 0.5 - dx, 0.5 - dy, 0.5 + dx, 0.5 + dy))
                    }
                    None => ("radialGradient", r#"cx="0.5" cy="0.5" r="0.7""#.to_string()),
                };
                let s: String = stops.iter().map(|(at, c)| format!(r#"<stop offset="{at:.4}" stop-color="{}" stop-opacity="{:.3}"/>"#, hexs(*c), c.0[3] as f64 / 255.0)).collect();
                let _ = write!(self.out.defs, r#"<{tag} id="g{id}" {geo}>{s}</{tag}>"#);
                format!(r#"fill="url(#g{id})""#)
            }
            _ => r#"fill="none""#.to_string(),
        }
    }

    fn image(&mut self, svg: &mut String, id: Option<&str>, rels: &Rels, [x, y, w, h]: [f64; 4], [l, t, r, b]: [f64; 4], clip: &str, own: bool) -> Result<bool> {
        let Some(p) = id.and_then(|i| rels.get(i)) else {
            self.out.lose("图片（PPT 里找不到）", own);
            return Ok(false);
        };
        if self.z.index_for_name(p).is_none() {
            self.out.lose("图片（PPT 里找不到）", own);
            return Ok(false);
        }
        let room = MAX_SLIDE_IMG_BYTES.saturating_sub(self.out.img_bytes);
        let max_raw = (room / 4) * 3;
        if max_raw == 0 {
            self.out.lose("图片（单页图片太多太大）", own);
            return Ok(false);
        }
        let limit = MAX_MEDIA.min(max_raw as u64);
        let Ok(data) = bytes(self.z, p, limit) else {
            let over_slide = limit < MAX_MEDIA && self.z.by_name(p).is_ok_and(|f| f.size() <= MAX_MEDIA);
            self.out.lose(if over_slide { "图片（单页图片太多太大）" } else { "图片（PPT 里找不到或太大）" }, own);
            return Ok(false);
        };
        let Some((mime, iw, ih)) = sniff(&data) else {
            let ext = Path::new(p).extension().map(|e| e.to_string_lossy().to_uppercase()).filter(|e| !e.is_empty()).unwrap_or_else(|| "认不出的".into());
            self.out.lose(format!("图片（{ext} 格式）"), own);
            return Ok(false);
        };
        if !fits(mime, iw, ih) {
            self.out.lose(format!("图片（{iw}×{ih}，太大）"), own);
            return Ok(false);
        }
        if !self.images.valid(p, mime, &data)? {
            self.out.lose("图片（数据损坏）", own);
            return Ok(false);
        }
        let b64_len = data.len().div_ceil(3).saturating_mul(4);
        if self.out.img_bytes.saturating_add(b64_len) > MAX_SLIDE_IMG_BYTES {
            self.out.lose("图片（单页图片太多太大）", own);
            return Ok(false);
        }
        self.out.img_bytes += b64_len;
        if self.out.dry {
            return Ok(true);
        }
        let (fw, fh) = (w / (1.0 - l - r).max(0.001), h / (1.0 - t - b).max(0.001));
        let id = self.out.id();
        let _ = write!(self.out.defs, r#"<clipPath id="c{id}">{clip}/></clipPath>"#);
        let _ = write!(svg, r#"<image x="{:.2}" y="{:.2}" width="{fw:.2}" height="{fh:.2}" preserveAspectRatio="none" clip-path="url(#c{id})" xlink:href="data:{mime};base64,{}"/>"#, x - l * fw, y - t * fh, base64::engine::general_purpose::STANDARD.encode(&data));
        Ok(true)
    }

    fn background(&mut self, parts: &[(&'d Document<'d>, &Rels)]) -> Result<()> {
        let [w, h] = self.page;
        for (d, rels) in parts {
            let Some(bg) = at(d.root_element(), &["cSld", "bg"]) else { continue };
            let fill = match kid(bg, "bgPr") {
                Some(pr) => self.look.fill(pr).map(|f| (f, None)),
                None => kid(bg, "bgRef").and_then(|r| self.theme_fill(r)),
            };
            match fill {
                Some((Fill::Pic(id, cut), theme)) => {
                    let mut s = String::new();
                    let clip = geom("rect", None, [0.0, 0.0, w, h], false, false).unwrap_or_default();
                    self.image(&mut s, id.as_deref(), theme.unwrap_or(rels), [0.0, 0.0, w, h], cut, &clip, true)?;
                    self.out.body += &s;
                }
                Some((f, _)) => {
                    let p = self.paint(&f);
                    let _ = write!(self.out.body, r#"<rect width="{w}" height="{h}" {p}/>"#);
                }
                None => self.out.lose("背景", true),
            }
            return Ok(());
        }
        Ok(())
    }

    fn inherit(&self, ph: N) -> [Option<N<'d>>; 2] {
        let ty = ph.attribute("type").unwrap_or("obj");
        let lay = self.layout.and_then(|(d, _)| find_ph(d, ty, ph.attribute("idx")));
        let mty = lay.and_then(ph_of).and_then(|p| p.attribute("type")).unwrap_or(ty);
        [self.master.and_then(|(d, _)| find_ph(d, mty, None)), lay]
    }

    fn tree(&mut self, t: N<'d>, rels: &Rels, xf: Xf, depth: usize, slide: bool, flip: (bool, bool)) -> Result<()> {
        for n in t.children().filter(|n| n.is_element()) {
            if hidden(n) {
                continue;
            }
            match n.tag_name().name() {
                "sp" | "cxnSp" => self.shape(n, rels, xf, slide, flip)?,
                "pic" => self.pic(n, rels, xf, slide)?,
                "grpSp" if depth >= MAX_DEPTH => self.out.lose("套得太深的组合", slide),
                "grpSp" => {
                    let g = at(n, &["grpSpPr", "xfrm"]);
                    let f = g.and_then(frame);
                    let inner = match (&f, g) {
                        (Some(f), Some(g)) => xf.inside(g, f),
                        _ => xf,
                    };
                    let before = std::mem::take(&mut self.out.body);
                    let turned = f.as_ref().map_or(flip, |f| (flip.0 ^ f.fh, flip.1 ^ f.fv));
                    self.tree(n, rels, inner, depth + 1, slide, turned)?;
                    let body = std::mem::replace(&mut self.out.body, before);
                    let t = f.map_or(String::new(), |f| turn(xf.rect(&f), f.rot, f.fh, f.fv));
                    let _ = write!(self.out.body, "<g{t}>{body}</g>");
                }
                "graphicFrame" => {
                    let uri = at(n, &["graphic", "graphicData"]).and_then(|g| g.attribute("uri")).unwrap_or("");
                    let what = if uri.contains("chart") {
                        "图表"
                    } else if uri.ends_with("/table") {
                        "表格"
                    } else if uri.contains("diagram") {
                        "SmartArt 图形"
                    } else if uri.contains("ole") {
                        "嵌入对象"
                    } else {
                        "其它对象"
                    };
                    self.out.lose(what, slide);
                }
                "AlternateContent" if depth >= MAX_DEPTH => self.out.lose("套得太深的对象", slide),
                "AlternateContent" => match kid(n, "Fallback") {
                    Some(f) => self.tree(f, rels, xf, depth + 1, slide, flip)?,
                    None => self.out.lose("新版 PPT 才有的对象", slide),
                },
                "nvGrpSpPr" | "grpSpPr" | "extLst" => {}
                "contentPart" => self.out.lose("墨迹", slide),
                _ => self.out.lose("其它对象", slide),
            }
        }
        Ok(())
    }

    fn shape(&mut self, n: N<'d>, rels: &Rels, xf: Xf, slide: bool, flip: (bool, bool)) -> Result<()> {
        let ph = ph_of(n);
        let has_text = kid(n, "txBody").is_some_and(has_words);
        if ph.is_some() && (!slide || !has_text) {
            return Ok(());
        }
        let [m, l] = ph.map_or([None, None], |p| self.inherit(p));
        let chain: Vec<N<'d>> = [m, l, Some(n)].into_iter().flatten().collect();
        let Some(f) = chain.iter().rev().find_map(|s| at(*s, &["spPr", "xfrm"]).and_then(frame)) else {
            if has_text && slide {
                self.out.bad.get_or_insert_with(|| "有文字但 PPT 里没写放在哪".into());
            }
            return Ok(());
        };
        let b = xf.rect(&f);
        let style = kid(n, "style");
        let sref = |k: &str| style.and_then(|s| kid(s, k)).filter(|r| r.attribute("idx").is_some_and(|i| i != "0"));
        let own_fill = [Some((n, rels)), l.zip(self.layout.map(|(_, r)| r)), m.zip(self.master.map(|(_, r)| r))]
            .into_iter().flatten().find_map(|(s, r)| self.look.fill(kid(s, "spPr")?).map(|f| (f, Some(r))));
        let (fill, fill_rels) = match own_fill {
            Some(f) => f,
            None => sref("fillRef").and_then(|r| self.theme_fill(r)).unwrap_or((Fill::None, None)),
        };
        let ln = chain.iter().rev().find_map(|s| at(*s, &["spPr", "ln"]));
        let stroke = match ln.and_then(|l| self.look.fill(l)) {
            Some(Fill::Solid(c)) => Some(c),
            Some(Fill::Grad(g, _)) => Some(g[0].1),
            Some(_) => None,
            None => sref("lnRef").and_then(|r| self.look.first(r)),
        };
        let width = ln.and_then(|l| num(l, "w")).unwrap_or(9_525.0) * xf.scale();
        let geo = chain.iter().rev().find_map(|s| kid(*s, "spPr").and_then(|p| p.children().find(|c| c.has_tag_name("prstGeom") || c.has_tag_name("custGeom"))));
        let prst = match geo {
            Some(g) if g.has_tag_name("prstGeom") => g.attribute("prst").unwrap_or("rect"),
            Some(_) => "",
            None => "rect",
        };
        let line = matches!(prst, "line" | "straightConnector1");
        let mut drew = false;
        let mut svg = String::new();
        if !matches!(fill, Fill::None) || stroke.is_some() {
            let adj = geo.and_then(|g| g.descendants().find(|d| d.has_tag_name("gd") && d.attribute("name") == Some("adj"))).and_then(|d| d.attribute("fmla")?.strip_prefix("val ")?.trim().parse().ok());
            match geom(prst, adj, b, f.fh && line, f.fv && line) {
                None => self.out.lose(if n.has_tag_name("cxnSp") { "连接线" } else if prst.is_empty() { "自由形状" } else { "形状" }, slide),
                Some(g) => {
                    if let Fill::Pic(id, cut) = &fill {
                        drew |= self.image(&mut svg, id.as_deref(), fill_rels.unwrap_or(rels), b, *cut, &g, slide)?;
                    }
                    let paint = if line || matches!(fill, Fill::Pic(..)) { r#"fill="none""#.to_string() } else { self.paint(&fill) };
                    let st = stroke.map_or(String::new(), |c| format!(r#" {} stroke-width="{:.2}""#, color_attr("stroke", c), width.max(0.5)));
                    if !paint.ends_with("\"none\"") || !st.is_empty() {
                        let _ = write!(svg, "{g} {paint}{st}/>");
                        drew = true;
                    }
                }
            }
        }
        if !svg.is_empty() {
            let _ = write!(self.out.body, "<g{}>{svg}</g>", turn(b, f.rot, f.fh && !line, f.fv && !line));
        }
        if has_text {
            let kind = ph.map_or("otherStyle", |p| kind(p.attribute("type").unwrap_or("obj")));
            let mut words = String::new();
            self.words(&mut words, &chain, b, xf.scale(), kind, sref("fontRef").and_then(|r| self.look.first(r)))?;
            let _ = write!(self.out.body, "<g{}>{words}</g>", turn(b, f.rot, flip.0, flip.1));
            drew = true;
        }
        if drew && slide {
            self.out.own += 1;
        }
        Ok(())
    }

    fn pic(&mut self, n: N<'d>, rels: &Rels, xf: Xf, slide: bool) -> Result<()> {
        let ph = ph_of(n);
        if ph.is_some() && !slide {
            return Ok(());
        }
        let [m, l] = ph.map_or([None, None], |p| self.inherit(p));
        let Some(f) = [Some(n), l, m].into_iter().flatten().find_map(|s| at(s, &["spPr", "xfrm"]).and_then(frame)) else {
            self.out.lose("图片（PPT 里没写放在哪）", slide);
            return Ok(());
        };
        let nv = at(n, &["nvPicPr", "nvPr"]);
        let has = |k: &str| nv.is_some_and(|v| v.descendants().any(|x| x.has_tag_name(k)));
        if has("videoFile") || has("quickTimeFile") {
            self.out.lose("视频（只画了封面）", false);
        } else if has("audioFile") {
            self.out.lose("声音", false);
        } else if has("media") {
            self.out.lose("视频或声音（只画了封面）", false);
        }
        let b = xf.rect(&f);
        let bf = kid(n, "blipFill");
        let id = bf.and_then(|f| kid(f, "blip")).and_then(|b| ns_attr(b, "embed"));
        let prst = at(n, &["spPr", "prstGeom"]).and_then(|g| g.attribute("prst")).unwrap_or("rect");
        let clip = geom(prst, None, b, false, false).or_else(|| geom("rect", None, b, false, false)).unwrap_or_default();
        let mut svg = String::new();
        if self.image(&mut svg, id, rels, b, bf.map_or([0.0; 4], crop), &clip, slide)? {
            let _ = write!(self.out.body, "<g{}>{svg}</g>", turn(b, f.rot, f.fh, f.fv));
            if slide {
                self.out.own += 1;
            }
        }
        Ok(())
    }

    fn words(&mut self, svg: &mut String, chain: &[N<'d>], [bx, by, bw, bh]: [f64; 4], k: f64, kind: &str, font_ref: Option<Rgba>) -> Result<()> {
        let Some(tx) = chain.last().and_then(|n| kid(*n, "txBody")) else { return Ok(()) };
        let (mut ins, mut anchor, mut wrap, mut scale, mut red) = ([91_440.0, 45_720.0, 91_440.0, 45_720.0], "t", true, 1.0, 0.0);
        for bp in chain.iter().filter_map(|s| at(*s, &["txBody", "bodyPr"])) {
            for (i, a) in ["lIns", "tIns", "rIns", "bIns"].into_iter().enumerate() {
                ins[i] = num(bp, a).unwrap_or(ins[i]);
            }
            anchor = bp.attribute("anchor").unwrap_or(anchor);
            wrap = bp.attribute("wrap").map_or(wrap, |w| w != "none");
            if let Some(f) = kid(bp, "normAutofit") {
                scale = num(f, "fontScale").map_or(1.0, |v| (v / 100_000.0).clamp(0.05, 1.0));
                red = num(f, "lnSpcReduction").map_or(0.0, |v| (v / 100_000.0).clamp(0.0, 0.9));
            } else if kid(bp, "noAutofit").is_some() || kid(bp, "spAutoFit").is_some() {
                (scale, red) = (1.0, 0.0);
            }
            if kid(bp, "prstTxWarp").is_some_and(|w| w.attribute("prst") != Some("textNoShape")) {
                self.out.lose("艺术字效果（按普通字画了）", false);
            }
            if bp.attribute("vert").is_some_and(|v| v != "horz") {
                self.out.lose("竖排文字（按横排画了）", false);
            }
        }
        if self.out.dry {
            return Ok(());
        }
        let mut srcs: Vec<N<'d>> = self.defaults.into_iter().chain(self.styles.and_then(|s| kid(s, kind))).collect();
        let base_n = srcs.len();
        srcs.extend(chain.iter().filter_map(|s| at(*s, &["txBody", "lstStyle"])));
        let [li, ti, ri, bi] = ins.map(|v| v * k);
        let (x0, y0, iw, ih) = (bx + li, by + ti, (bw - li - ri).max(1.0), bh - ti - bi);
        let (page_h, budget) = (self.page[1] as f32, MAX_INK * self.page[0] * self.page[1]);
        let fonts = self.font_dirs;
        let eng = self.text.get_or_insert_with(|| TextEngine::new(crate::cover::fonts_of(fonts)));
        let look = &self.look;
        let mut laid: Vec<Laid> = Vec::new();
        let mut nums = [0u32; 10];
        for p in tx.children().filter(|c| c.has_tag_name("p")) {
            let ppr = kid(p, "pPr");
            let lvl = ppr.and_then(|x| num(x, "lvl")).unwrap_or(0.0).clamp(0.0, 8.0) as usize;
            let lv = format!("lvl{}pPr", lvl + 1);
            let mut para = Para::new(look);
            for s in &srcs[..base_n] {
                if let Some(x) = kid(*s, &lv) {
                    para.apply(x, look);
                }
            }
            if let Some(c) = font_ref {
                para.run.color = c;
            }
            for s in srcs[base_n..].iter().copied().chain(ppr) {
                if let Some(x) = if s.has_tag_name("pPr") { Some(s) } else { kid(s, &lv) } {
                    para.apply(x, look);
                }
            }
            let (mut s, mut runs) = (String::new(), Vec::<(usize, usize, RunP)>::new());
            for r in p.children().filter(|c| c.is_element()) {
                match r.tag_name().name() {
                    "r" | "fld" => {
                        let mut rp = para.run.clone();
                        if let Some(x) = kid(r, "rPr") {
                            rp.apply(x, look);
                        }
                        let from = s.chars().count();
                        s.extend(kid(r, "t").and_then(|t| t.text()).unwrap_or("").chars().map(|c| if c == '\u{b}' { '\n' } else { c }));
                        runs.push((from, s.chars().count(), rp));
                    }
                    "br" => s.push('\n'),
                    _ => {}
                }
            }
            let base = runs.iter().find(|r| r.1 > r.0).map(|r| r.2.clone()).unwrap_or_else(|| {
                let mut rp = para.run.clone();
                if let Some(x) = kid(p, "endParaRPr") {
                    rp.apply(x, look);
                }
                rp
            });
            if runs.iter().any(|(a, b, rp)| b > a && rp.i != base.i) {
                self.out.lose("混排斜体（按段首样式画了）", false);
            }
            if runs.iter().any(|(a, b, rp)| b > a && rp.u != base.u) {
                self.out.lose("混排下划线（按段首样式画了）", false);
            }
            let px = |rp: &RunP| (rp.sz / 100.0 * PT * k * scale) as f32;
            let size = px(&base).clamp(1.0, page_h);
            let lh = ((if para.ln.0 { para.ln.1 / 100.0 * PT * k / size as f64 } else { 1.2 * para.ln.1 }) * (1.0 - red)).max(0.5) as f32;
            let spc = |(pts, v): (bool, f64)| if pts { v / 100.0 * PT * k } else { v * size as f64 * 1.2 };
            let style = TextStyle {
                families: look.families(&base),
                size,
                weight: if base.b { 700 } else { 400 },
                italic: base.i,
                underline: base.u,
                line_height: lh,
                align: para.algn,
                fill: Paint::Solid(base.color),
                runs: runs
                    .iter()
                    .filter(|r| r.1 > r.0 && r.2 != base)
                    .map(|(a, b, rp)| Run {
                        from: *a,
                        to: *b,
                        family: look.families(rp).into_iter().next().filter(|f| look.families(&base).first() != Some(f)),
                        size: (rp.sz != base.sz).then(|| (px(rp).min(page_h) / size).max(0.05)),
                        weight: (rp.b != base.b).then_some(if rp.b { 700 } else { 400 }),
                        color: (rp.color != base.color).then_some(rp.color),
                    })
                    .collect(),
                ..TextStyle::default()
            };
            let words = !s.trim().is_empty();
            let label = match (&para.bu, words) {
                (Bu::Char(c), true) => Some(symbol(c, para.bu_font.as_deref())),
                (Bu::Num(ty, start), true) => {
                    nums[lvl] = if nums[lvl] == 0 { *start } else { nums[lvl] + 1 };
                    Some(number(ty, nums[lvl]))
                }
                _ => None,
            };
            if !matches!(para.bu, Bu::Num(..)) {
                nums[lvl] = 0;
            }
            nums[lvl + 1..].iter_mut().for_each(|x| *x = 0);
            let ink = s.chars().count() as f64 * (size as f64).powi(2);
            if self.out.ink + ink > budget {
                self.out.lose("字太多太大（没画全）", true);
                continue;
            }
            self.out.ink += ink;
            let mut x = x0 + para.mar_l * k;
            let bullet = label.map(|l| {
                let families = para.bu_font.clone().filter(|f| !is_symbol(f)).into_iter().chain(style.families.clone()).collect();
                let bs = (size * para.bu_size as f32).clamp(1.0, page_h);
                let bst = TextStyle { families, size: bs, weight: style.weight, line_height: lh * size / bs, align: Align::Left, fill: Paint::Solid(para.bu_color.unwrap_or(base.color)), ..TextStyle::default() };
                (eng.draw_text(&l, &bst, Fit::default(), &[]), x0 + (para.mar_l + para.indent) * k)
            });
            if let Some((d, bx)) = &bullet {
                x = x.max(bx + d.size.0 as f64 + size as f64 * 0.25);
            }
            let w = (x0 + iw - x).max(size as f64);
            let text = words.then(|| eng.draw_text(&s, &style, Fit { max: wrap.then_some(w as f32), balance: false }, &[]));
            let h = text.as_ref().map_or(size * lh, |d| d.size.1) as f64;
            laid.push(Laid { text, bullet, x, w, h, bef: spc(para.bef), aft: spc(para.aft), align: para.algn });
        }
        let total: f64 = laid.iter().enumerate().map(|(i, p)| p.h + if i > 0 { p.bef } else { 0.0 } + if i + 1 < laid.len() { p.aft } else { 0.0 }).sum();
        let mut y = match anchor {
            "ctr" => y0 + (ih - total) / 2.0,
            "b" => y0 + ih - total,
            _ => y0,
        };
        for (i, p) in laid.iter().enumerate() {
            if i > 0 {
                y += p.bef;
            }
            if let Some(d) = &p.text {
                let left = match p.align {
                    Align::Left => p.x,
                    Align::Center => p.x + (p.w - d.size.0 as f64) / 2.0,
                    Align::Right => p.x + p.w - d.size.0 as f64,
                };
                put(svg, d, left, y);
            }
            if let Some((d, bx)) = &p.bullet {
                put(svg, d, *bx, y);
            }
            y += p.h + p.aft;
        }
        Ok(())
    }
}

pub(super) struct Deck {
    pub z: Zip,
    images: Images,
    size: (f64, f64),
    pres: String,
    font_dirs: Vec<PathBuf>,
    text: Option<TextEngine>,
}

impl Deck {
    pub fn new(z: Zip, size: (f64, f64), pres: String, font_dirs: &[PathBuf], tools: &yunxin_media::Tools, dir: &Path) -> Deck {
        let images = Images { tools: tools.clone(), dir: dir.into(), checked: HashMap::new() };
        Deck { z, images, size, pres, font_dirs: font_dirs.to_vec(), text: None }
    }

    pub fn page(&mut self, path: &str, (w, h): (u32, u32), out: Option<&Path>) -> Result<std::result::Result<Vec<String>, String>> {
        let slide = part(&mut self.z, Some(path), "/slideLayout")?.ok_or_else(|| oops(format!("PPT 里少了 {path}")))?;
        let layout = part(&mut self.z, slide.up.as_deref(), "/slideMaster")?;
        let master = part(&mut self.z, layout.as_ref().and_then(|l| l.up.as_deref()), "/theme")?;
        let theme = part(&mut self.z, master.as_ref().and_then(|m| m.up.as_deref()), "/image")?;
        fn parse<'x>(x: &'x str, path: &str) -> Result<Document<'x>> {
            Document::parse(x).map_err(|e| oops(format!("PPT 里 {path} 这页（或它的版式、母版）坏了：{e}")))
        }
        let sd = parse(&slide.xml, path)?;
        let ld = layout.as_ref().map(|p| parse(&p.xml, path)).transpose()?;
        let md = master.as_ref().map(|p| parse(&p.xml, path)).transpose()?;
        let td = theme.as_ref().map(|p| parse(&p.xml, path)).transpose()?;
        let pd = parse(&self.pres, path)?;
        let (sw, sh) = self.size;
        let mut p = Painter {
            z: &mut self.z,
            images: &mut self.images,
            text: &mut self.text,
            font_dirs: &self.font_dirs,
            look: Look::new(td.as_ref(), md.as_ref()),
            defaults: at(pd.root_element(), &["defaultTextStyle"]),
            styles: md.as_ref().and_then(|d| at(d.root_element(), &["txStyles"])),
            layout: ld.as_ref().zip(layout.as_ref().map(|l| &l.rels)),
            master: md.as_ref().zip(master.as_ref().map(|m| &m.rels)),
            fmt: td.as_ref().and_then(|d| d.descendants().find(|n| n.has_tag_name("fmtScheme"))),
            theme_rels: theme.as_ref().map(|p| &p.rels),
            page: [w as f64, h as f64],
            out: Out { dry: out.is_none(), ..Out::default() },
        };
        let xf = Xf { sx: w as f64 / sw, sy: h as f64 / sh, tx: 0.0, ty: 0.0 };
        let mut bgs = vec![(&sd, &slide.rels)];
        bgs.extend(p.layout);
        bgs.extend(p.master);
        p.background(&bgs)?;
        if shows_master(&sd) {
            if let (Some(d), Some(m)) = (md.as_ref(), master.as_ref()) {
                if let Some(t) = sp_tree(d).filter(|_| ld.as_ref().is_none_or(shows_master)) {
                    p.tree(t, &m.rels, xf, 0, false, (false, false))?;
                }
            }
            if let (Some(d), Some(l)) = (ld.as_ref(), layout.as_ref()) {
                if let Some(t) = sp_tree(d) {
                    p.tree(t, &l.rels, xf, 0, false, (false, false))?;
                }
            }
        }
        if let Some(t) = sp_tree(&sd) {
            p.tree(t, &slide.rels, xf, 0, true, (false, false))?;
        }
        let o = p.out;
        if let Some(b) = o.bad {
            return Ok(Err(b));
        }
        if o.own == 0 && o.own_lost {
            return Ok(Err(format!("整页只有{}这类软件画不了的东西", o.lost.join("、"))));
        }
        if let Some(file) = out {
            let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><defs>{}</defs><rect width="{w}" height="{h}" fill="#ffffff"/>{}</svg>"##, o.defs, o.body);
            let pm = yunxin_templates::gpu::raster(&svg).ok_or_else(|| oops(format!("PPT 里 {path} 这页画不出来")))?;
            yunxin_render::harness::write_png(file, pm.width(), pm.height(), pm.data()).map_err(|e| io_err(format!("存不了 {}", file.display()), e))?;
        }
        Ok(Ok(o.lost))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_numbers_images() {
        assert_eq!(lum([1.0, 0.0, 0.0], 0.5, 0.0).map(|x| (x * 255.0).round() as u8), [128, 0, 0]);
        assert_eq!(lum([0.5, 0.5, 0.5], 1.0, 0.5).map(|x| (x * 255.0).round() as u8), [255, 255, 255]);
        assert_eq!((number("arabicPeriod", 3), number("alphaLcParenR", 2), number("romanUcPeriod", 4), number("arabicParenBoth", 12)), ("3.".into(), "b)".into(), "IV.".into(), "(12)".into()));
        assert_eq!((symbol("§", Some("Wingdings")), symbol("•", Some("Arial")), symbol("-", None)), ("■".into(), "•".into(), "-".into()));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(30_000u32.to_be_bytes());
        png.extend(20u32.to_be_bytes());
        assert_eq!(sniff(&png), Some(("image/png", 30_000, 20)));
        assert_eq!(sniff(b"GIF89a\x10\x00\x08\x00"), Some(("image/gif", 16, 8)));
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0, 0, 0xff, 0xc0, 0x00, 0x11, 8, 0x01, 0x00, 0x02, 0x00, 3, 0, 0];
        assert_eq!(sniff(&jpeg), Some(("image/jpeg", 512, 256)));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();
        webp.extend([99, 0, 0, 49, 0, 0]);
        assert_eq!(sniff(&webp), Some(("image/webp", 100, 50)));
        assert_eq!(sniff(b"\x01\x00\x00\x00EMF"), None);
        assert!(fits("image/png", 4000, 4000) && !fits("image/png", 5000, 4000) && fits("image/jpeg", 6000, 4000) && !fits("image/jpeg", 20_000, 100) && !fits("image/png", 0, 10));
    }
}
