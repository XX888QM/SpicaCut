
use std::path::Path;

use yunxin_core::{Curves, Hsl, HslBand, Visual, Wheel};

use crate::css::{self, Decl};
use crate::report::{Level, Report};

const HSL_AT: [f64; 8] = [0.2, 0.28, 0.335, 0.42, 0.675, 0.83, 0.91, 0.972];
const HSL_LUM: f64 = 0.6;
const HSL_TOWARD: f64 = 0.45;
const HSL_TURN: f64 = 0.06;

pub fn carry(style: &[Decl], draft_dir: &Path, vis: &mut Visual, who: &str, rep: &mut Report) {
    let Some(v) = css::last(style, "--of-lut") else { return };
    let urls: Vec<String> = css::split_ws(v)
        .into_iter()
        .filter_map(|t| t.strip_prefix("url(").and_then(|x| x.strip_suffix(')')))
        .map(|x| x.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .collect();
    if vis.lut.as_deref().is_some_and(|l| l.to_lowercase().ends_with(".ctf")) {
        vis.lut = urls.iter().find(|u| u.to_lowercase().ends_with(".cube")).cloned();
    }
    for u in &urls {
        let name = u.rsplit('/').next().unwrap_or(u).to_lowercase();
        if !name.ends_with(".ctf") || name.starts_with("out-") || name.starts_with("filter-") {
            continue;
        }
        if name.starts_with("in-") {
            if name != "in-rec709.ctf" {
                rep.add(Level::丢失, who, format!("素材按 {name} 进调色（摄影机 log、HDR），新版没有这一步，颜色按普通视频画"));
            }
            continue;
        }
        match std::fs::read_to_string(draft_dir.join(u)) {
            Ok(text) => layer(&text, vis, who, rep),
            Err(_) => rep.add(Level::丢失, who, format!("调色文件 {u} 读不到，这一层调色没带过来")),
        }
    }
}

fn layer(text: &str, vis: &mut Visual, who: &str, rep: &mut Report) {
    for (tag, name, body) in ops(text) {
        match name.as_str() {
            "hsl" => match hsl(&body) {
                Some(h) => vis.hsl = h,
                None => rep.add(Level::丢失, who, "HSL 不是现版 HSL 页的滑块写的（点数、位置对不上），没带过来"),
            },
            "curves" => curves(&body, vis, who, rep),
            "adjust-tone" => tone(&body, vis, who, rep),
            _ => {
                let what = match name.as_str() {
                    "adjust" => "曝光、色温、色调、对比度、饱和度",
                    "adjust-vibrance" => "自然饱和度",
                    "adjust-fade" => "褪色",
                    "balance" => "自动调色",
                    "hue-curves" => "色相曲线",
                    _ => "",
                };
                let who_what = if what.is_empty() { format!("调色里的 {tag}「{name}」") } else { format!("调色里的{what}") };
                rep.add(Level::丢失, who, format!("{who_what}新版这次没带过来"));
            }
        }
    }
}

fn ops(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let Some(start) = text.find("<ProcessList").and_then(|i| text[i..].find('>').map(|j| i + j + 1)) else { return out };
    let mut rest = &text[start..];
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt..];
        if rest.starts_with("</ProcessList") {
            break;
        }
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |e| &rest[e + 3..]);
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let open = &rest[1..gt];
        let tag: String = open.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':' || *c == '-').collect();
        let name = attr(open, "name").unwrap_or_default();
        if open.ends_with('/') || tag.is_empty() {
            out.push((tag, name, String::new()));
            rest = &rest[gt + 1..];
            continue;
        }
        let close = format!("</{tag}>");
        let Some(end) = rest.find(&close) else { break };
        out.push((tag.clone(), name, rest[gt + 1..end].to_string()));
        rest = &rest[end + close.len()..];
    }
    out
}

fn attr(open: &str, key: &str) -> Option<String> {
    let at = open.find(&format!(" {key}=\""))? + key.len() + 3;
    Some(open[at..at + open[at..].find('"')?].to_string())
}

fn points(body: &str, tag: &str) -> Option<Vec<[f64; 2]>> {
    let inner = &body[body.find(&format!("<{tag}>"))?..];
    let cp = &inner[inner.find("<ControlPoints>")? + 15..];
    let nums: Vec<f64> = cp[..cp.find("</ControlPoints>")?].split_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?;
    nums.len().is_multiple_of(2).then(|| nums.chunks(2).map(|p| [p[0], p[1]]).collect())
}

fn gap(i: usize, dir: f64) -> f64 {
    let b = HSL_AT[(i as i64 + dir as i64).rem_euclid(8) as usize];
    HSL_TURN.min(HSL_TOWARD * ((((b - HSL_AT[i]) * dir) % 1.0 + 1.0) % 1.0))
}

fn hsl(body: &str) -> Option<Hsl> {
    let mut v = [[0.0f64; 3]; 8];
    for (k, tag) in ["HueHue", "HueSat", "HueLum"].iter().enumerate() {
        let Some(p) = points(body, tag) else { continue };
        let plain = p.len() == 6 && p.iter().all(|q| if k == 0 { q[0] == q[1] } else { q[1] == 1.0 });
        if plain {
            continue;
        }
        if p.len() != 8 || p.iter().zip(HSL_AT).any(|(q, at)| (q[0] - at).abs() > 1e-4) {
            return None;
        }
        for (i, q) in p.iter().enumerate() {
            v[i][k] = match k {
                0 => {
                    let d = q[1] - HSL_AT[i];
                    d / gap(i, if d < 0.0 { -1.0 } else { 1.0 })
                }
                1 => q[1] - 1.0,
                _ => (q[1] - 1.0) / HSL_LUM,
            };
        }
    }
    let b = |i: usize| {
        let r = |x: f64| (x.clamp(-1.0, 1.0) * 1000.0).round() / 1000.0;
        HslBand { hue: r(v[i][0]), saturation: r(v[i][1]), lightness: r(v[i][2]) }
    };
    Some(Hsl { red: b(0), orange: b(1), yellow: b(2), green: b(3), cyan: b(4), blue: b(5), purple: b(6), magenta: b(7) })
}

fn curves(body: &str, vis: &mut Visual, who: &str, rep: &mut Report) {
    if body.contains("<Slopes>") {
        rep.add(Level::近似, who, "曲线写了斜率，新版按点自己估斜率，弯法略有不同");
    }
    let get = |tag| points(body, tag).filter(|p| !p.iter().all(|q| q[0] == q[1])).unwrap_or_default();
    vis.curves = Curves { master: get("Master"), red: get("Red"), green: get("Green"), blue: get("Blue") };
}

fn tone(body: &str, vis: &mut Visual, who: &str, rep: &mut Report) {
    let zone = |tag: &str| -> Option<[f64; 4]> {
        let at = body.find(&format!("<{tag} "))?;
        let open = &body[at..at + body[at..].find('>')?];
        let rgb: Vec<f64> = attr(open, "rgb")?.split_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?;
        let m: f64 = attr(open, "master")?.parse().ok()?;
        (rgb.len() == 3).then(|| [rgb[0], rgb[1], rgb[2], m])
    };
    let r = |x: f64| (x * 1e5).round() / 1e5;
    let wheel = |g: Option<[f64; 4]>| g.map_or_else(Wheel::default, |g| Wheel { r: r(g[0] - 1.0), g: r(g[1] - 1.0), b: r(g[2] - 1.0), level: r(g[3] - 1.0) });
    vis.wheels.shadows = wheel(zone("Shadows"));
    vis.wheels.midtones = wheel(zone("Midtones"));
    vis.wheels.highlights = wheel(zone("Highlights"));
    let off = |g: Option<[f64; 4]>| g.is_some_and(|g| g.iter().any(|x| (x - 1.0).abs() > 1e-6));
    if off(zone("Whites")) || off(zone("Blacks")) || attr(body.find("<SContrast").map_or("", |i| &body[i..]), "master").is_some_and(|m| m.parse::<f64>().is_ok_and(|m| (m - 1.0).abs() > 1e-6)) {
        rep.add(Level::丢失, who, "调色里的白色、黑色两档（和 S 对比度）新版没有，没带过来");
    }
    if off(zone("Shadows")) || off(zone("Midtones")) || off(zone("Highlights")) {
        rep.add(Level::说明, who, "现版的阴影、高光、鲜明度滑块和色轮带成了新版的色轮（外圈是亮暗），同一个调法");
    }
}
