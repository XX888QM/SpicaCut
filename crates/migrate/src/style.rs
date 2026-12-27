
use crate::css::{self, Decl, Sheet};
use crate::report::{Level, Report};
use std::collections::BTreeMap;
use yunxin_core::keyframe::{Ease, Keyframe, Prop};
use yunxin_core::model::{Adjust, BlendMode, Crop, EffectRef, Mask, MaskShape, Transform, Visual};
use yunxin_core::time::{secs, Us};

#[derive(Clone, Copy, Debug)]
pub struct TimeMap {
    pub src_in: f64,
    pub src_out: f64,
    pub speed: f64,
    pub reverse: bool,
    pub len: f64,
}

impl TimeMap {
    pub fn src(&self, t: f64) -> f64 {
        if self.reverse {
            self.src_out - t * self.speed
        } else {
            self.src_in + t * self.speed
        }
    }
}

fn us(t: f64) -> Us {
    secs(t)
}

pub struct Placed {
    pub transform: Transform,
    pub crop: Crop,
    pub box_wh: (f64, f64),
    pub image_box: (f64, f64, f64, f64),
    pub has_box: bool,
}

fn object_position(s: Option<&str>) -> (f64, f64) {
    let mut p = (0.5, 0.5);
    let Some(s) = s else { return p };
    let toks: Vec<&str> = s.split_whitespace().collect();
    let one = |t: &str| match t {
        "left" | "top" => Some(0.0),
        "right" | "bottom" => Some(1.0),
        "center" => Some(0.5),
        x => css::parse_num_pct(x).filter(|_| x.ends_with('%')),
    };
    match toks.as_slice() {
        [a] => match *a {
            "top" | "bottom" => p.1 = one(a).unwrap_or(0.5),
            _ => p.0 = one(a).unwrap_or(0.5),
        },
        [a, b] => {
            p = (one(a).unwrap_or(0.5), one(b).unwrap_or(0.5));
            if matches!(*a, "top" | "bottom") && matches!(*b, "left" | "right" | "center") {
                p = (one(b).unwrap_or(0.5), one(a).unwrap_or(0.5));
            }
        }
        _ => {}
    }
    p
}

pub fn placement(style: &[Decl], stage: (f64, f64), media: Option<(f64, f64)>, page: bool, who: &str, rep: &mut Report) -> Placed {
    let (sw, sh) = stage;
    let len = |p: &str| css::last(style, p).and_then(|v| css::parse_len(v, stage));
    for p in ["left", "top", "width", "height"] {
        if let Some(v) = css::last(style, p) {
            if css::parse_len(v, stage).is_none() {
                rep.add(Level::丢失, who, format!("{p}: {v} 读不懂（只认 px、vw、vh），这一项按没写算"));
            }
        }
    }
    let (left, top, w, h) = (len("left"), len("top"), len("width"), len("height"));
    let has_box = left.is_some() || top.is_some() || w.is_some() || h.is_some();
    if w.is_some_and(|x| x <= 0.0) || h.is_some_and(|y| y <= 0.0) {
        rep.add(Level::近似, who, "画面框的宽或高不大于 0，保留片段，画面按全透明处理");
        return Placed { transform: Transform::default(), crop: Crop::default(), box_wh: (0.0, 0.0), image_box: (0.0, 0.0, sw, sh), has_box };
    }
    let (mw, mh) = media.filter(|&(w, h)| w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).unwrap_or(match (w, h) {
        (Some(w), Some(h)) => (w, h),
        _ => (sw, sh),
    });
    let (bw, bh) = match (w, h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * mh / mw),
        (None, Some(h)) => (h * mw / mh, h),
        (None, None) if has_box => (mw, mh),
        _ => (sw, sh),
    };
    let (l, t) = (left.unwrap_or((sw - bw) / 2.0), top.unwrap_or((sh - bh) / 2.0));
    let (cx, cy) = (l + bw / 2.0 - sw / 2.0, t + bh / 2.0 - sh / 2.0);
    let rotation = css::last(style, "rotate").and_then(|v| css::parse_angle(v.split_whitespace().last()?)).unwrap_or(0.0);
    let mut tr = Transform { x: cx, y: cy, rotation, ..Transform::default() };
    let mut crop = Crop::default();
    let mut image_box = (0.0, 0.0, bw, bh);
    if !page {
        let c = (sw / mw).min(sh / mh);
        let fit = css::last(style, "object-fit").unwrap_or("contain");
        let k_contain = (bw / mw).min(bh / mh);
        match fit {
            "contain" => {
                tr.scale_x = k_contain / c;
                tr.scale_y = tr.scale_x;
                let (px, py) = object_position(css::last(style, "object-position"));
                tr.x += (bw - mw * k_contain) * (px - 0.5);
                tr.y += (bh - mh * k_contain) * (py - 0.5);
            }
            "fill" => {
                tr.scale_x = bw / mw / c;
                tr.scale_y = bh / mh / c;
            }
            "cover" => {
                let k = (bw / mw).max(bh / mh);
                tr.scale_x = k / c;
                tr.scale_y = tr.scale_x;
                let (px, py) = object_position(css::last(style, "object-position"));
                let (ch, cv) = ((1.0 - bw / k / mw).max(0.0), (1.0 - bh / k / mh).max(0.0));
                crop = Crop { left: ch * px, right: ch * (1.0 - px), top: cv * py, bottom: cv * (1.0 - py) };
                tr.x = cx - (crop.left - crop.right) / 2.0 * mw * k;
                tr.y = cy - (crop.top - crop.bottom) / 2.0 * mh * k;
            }
            "none" | "scale-down" => {
                let k = if fit == "none" { 1.0 } else { k_contain.min(1.0) };
                tr.scale_x = k / c;
                tr.scale_y = tr.scale_x;
                if fit == "none" && (mw > bw + 0.5 || mh > bh + 0.5) {
                    rep.add(Level::近似, who, "object-fit: none 比框大的部分本来要被裁掉，新版按整张画面放，没裁");
                }
            }
            other => {
                rep.add(Level::近似, who, format!("object-fit: {other} 不认得，按 contain 放"));
                tr.scale_x = k_contain / c;
                tr.scale_y = tr.scale_x;
            }
        }
        let (iw, ih) = (mw * c * tr.scale_x, mh * c * tr.scale_y);
        image_box = (tr.x - cx + (bw - iw) / 2.0, tr.y - cy + (bh - ih) / 2.0, iw, ih);
    }
    Placed { transform: tr, crop, box_wh: (bw, bh), image_box, has_box }
}

fn resolve_vars(s: &str) -> String {
    let mut out = s.to_string();
    while let Some(i) = out.find("var(") {
        let mut depth = 0;
        let mut end = None;
        for (j, ch) in out[i..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i + j);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(e) = end else { break };
        let inner = &out[i + 4..e];
        let dflt = inner.split_once(',').map_or("", |x| x.1).trim().to_string();
        out.replace_range(i..=e, &dflt);
    }
    out
}

fn fn_args(tok: &str) -> Option<(&str, &str)> {
    let (n, rest) = tok.split_once('(')?;
    Some((n.trim(), rest.trim_end().strip_suffix(')')?))
}

fn effect(name: &str, params: &[(&str, f64)]) -> EffectRef {
    EffectRef { name: name.to_string(), params: params.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>() }
}

fn pack_rgb(c: [u8; 4]) -> f64 {
    ((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32) as f64
}

fn blend_of(s: &str) -> Option<BlendMode> {
    Some(match s {
        "normal" => BlendMode::Normal,
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        "darken" => BlendMode::Darken,
        "lighten" => BlendMode::Lighten,
        "color-dodge" => BlendMode::ColorDodge,
        "color-burn" => BlendMode::ColorBurn,
        "hard-light" => BlendMode::HardLight,
        "soft-light" => BlendMode::SoftLight,
        "difference" => BlendMode::Difference,
        "exclusion" => BlendMode::Exclusion,
        "plus-lighter" | "plus-darker" => BlendMode::Add,
        "hue" => BlendMode::Hue,
        "saturation" => BlendMode::Saturation,
        "color" => BlendMode::Color,
        "luminosity" => BlendMode::Luminosity,
        _ => return None,
    })
}

const HANDLED: [&str; 17] = [
    "left", "top", "width", "height", "rotate", "object-fit", "object-position", "opacity", "mix-blend-mode", "border-radius", "clip-path", "filter", "animation", "--clip-length", "--of-lut", "-webkit-clip-path",
    "will-change",
];

fn px_or_pct(v: &str, whole: f64, stage: (f64, f64)) -> Option<f64> {
    if v.ends_with('%') {
        css::parse_num_pct(v).map(|p| p * whole).filter(|n| n.is_finite())
    } else {
        css::parse_len(v, stage)
    }
}

fn clip_path(v: &str, placed: &Placed, stage: (f64, f64), vis: &mut Visual, crop: &mut Crop, who: &str, rep: &mut Report) {
    let (bw, bh) = placed.box_wh;
    let Some((name, args)) = fn_args(v.trim()) else {
        rep.add(Level::丢失, who, format!("clip-path: {v} 读不懂，没带过来"));
        return;
    };
    match name {
        "inset" => {
            let (shape, round) = args.split_once(" round ").map_or((args, None), |(a, r)| (a, Some(r)));
            let toks = css::split_ws(shape);
            let (ix, iy, iw, ih) = placed.image_box;
            let sides = match toks.as_slice() {
                [a] => Some([a; 4]),
                [a, b] => Some([a, b, a, b]),
                [a, b, c] => Some([a, b, c, b]),
                [a, b, c, d] => Some([a, b, c, d]),
                _ => None,
            };
            let Some([t, r, b, l]) = sides.and_then(|[t, r, b, l]| Some([px_or_pct(t, bh, stage)?, px_or_pct(r, bw, stage)?, px_or_pct(b, bh, stage)?, px_or_pct(l, bw, stage)?])) else {
                rep.add(Level::丢失, who, format!("clip-path: inset({args}) 读不懂，没带过来"));
                return;
            };
            let clipped = Crop {
                top: crop.top.max((t - iy) / ih),
                right: crop.right.max((r - (bw - ix - iw)) / iw),
                bottom: crop.bottom.max((b - (bh - iy - ih)) / ih),
                left: crop.left.max((l - ix) / iw),
            };
            if clipped.left + clipped.right >= 1.0 || clipped.top + clipped.bottom >= 1.0 {
                vis.opacity = 0.0;
                rep.add(Level::近似, who, "裁剪后画面为空，按全透明处理");
                return;
            }
            *crop = clipped;
            if let Some(r) = round.and_then(|r| r.split_whitespace().next()) {
                if let Some(px) = px_or_pct(r, bw.min(bh), stage) {
                    vis.corner_radius = (px / bw.min(bh)).clamp(0.0, 0.5);
                }
            }
        }
        "circle" | "ellipse" => {
            let (shape, at) = args.split_once(" at ").map_or((args, "50% 50%"), |(a, b)| (a, b));
            let radii: Vec<&str> = css::split_ws(shape);
            let rx = radii.first().and_then(|t| px_or_pct(t, if name == "circle" { bw.min(bh) } else { bw }, stage));
            let ry = if name == "circle" { rx } else { radii.get(1).and_then(|t| px_or_pct(t, bh, stage)) };
            let pos: Vec<&str> = at.split_whitespace().collect();
            let cx = pos.first().and_then(|t| px_or_pct(t, bw, stage)).map(|x| x / bw);
            let cy = pos.get(1).and_then(|t| px_or_pct(t, bh, stage)).map(|y| y / bh);
            match (rx, ry, cx, cy) {
                (Some(rx), Some(ry), Some(cx), Some(cy)) => {
                    vis.mask = Some(Mask { shape: MaskShape::Ellipse, x: cx - 0.5, y: cy - 0.5, w: 2.0 * rx / bw, h: 2.0 * ry / bh, rotation: 0.0, feather: 0.0, radius: 0.0, invert: false });
                }
                _ => rep.add(Level::丢失, who, format!("clip-path: {name}({args}) 的半径或位置读不懂，没带过来")),
            }
        }
        other => rep.add(Level::丢失, who, format!("clip-path 的 {other}() 新版没有对应的蒙版，没带过来")),
    }
}

fn hue180(d: f64) -> f64 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}

pub fn glow_radius(style: &[Decl]) -> Option<f64> {
    let v = resolve_vars(css::last(style, "filter")?);
    css::split_ws(&v).into_iter().filter_map(fn_args).filter(|(n, _)| *n == "drop-shadow").find_map(|(_, args)| {
        css::split_ws(args).get(2).and_then(|t| css::parse_len(t, (0.0, 0.0))).filter(|r| *r > 0.0)
    })
}

fn filters(v: &str, vis: &mut Visual, who: &str, rep: &mut Report) {
    let v = resolve_vars(v);
    let mut chain: Vec<(String, f64)> = Vec::new();
    for tok in css::split_ws(&v) {
        let Some((name, args)) = fn_args(tok) else {
            if tok != "none" {
                rep.add(Level::丢失, who, format!("filter 里的「{tok}」读不懂，没带过来"));
            }
            continue;
        };
        let num = css::parse_num_pct(args).unwrap_or(f64::NAN);
        if num.is_finite() && matches!(name, "brightness" | "contrast" | "saturate" | "grayscale" | "invert" | "sepia") {
            chain.push((name.to_string(), num.max(0.0)));
        }
        match name {
            "brightness" if num.is_finite() => vis.adjust.brightness = (num - 1.0).clamp(-1.0, 1.0),
            "contrast" if num.is_finite() => vis.adjust.contrast = (num - 1.0).clamp(-1.0, 1.0),
            "saturate" if num.is_finite() => vis.adjust.saturation = (num - 1.0).clamp(-1.0, 1.0),
            "blur" => match css::parse_len(args, (0.0, 0.0)) {
                Some(px) => vis.adjust.blur = px.max(0.0),
                None => rep.add(Level::丢失, who, format!("filter: blur({args}) 读不懂，没带过来")),
            },
            "hue-rotate" => match css::parse_angle(args) {
                Some(d) => {
                    vis.adjust.hue = hue180(d);
                    chain.push((name.to_string(), d));
                }
                None => rep.add(Level::丢失, who, format!("filter: hue-rotate({args}) 读不懂，没带过来")),
            },
            "grayscale" if num.is_finite() => vis.adjust.grayscale = num.clamp(0.0, 1.0),
            "invert" if num.is_finite() => vis.adjust.invert = num.clamp(0.0, 1.0),
            "sepia" if num.is_finite() => {}
            "drop-shadow" => {}
            "brightness" | "contrast" | "saturate" | "grayscale" | "invert" | "sepia" => rep.add(Level::丢失, who, format!("filter: {tok} 读不懂，没带过来")),
            other => rep.add(Level::丢失, who, format!("filter 的 {other}() 新版没有对应，没带过来")),
        }
    }
    let odd = |n: &str, a: f64| (n == "contrast" || n == "saturate") && a != 1.0 || n == "sepia" && a > 0.0;
    if chain.iter().any(|(n, a)| odd(n, *a)) {
        let a = &mut vis.adjust;
        (a.brightness, a.contrast, a.saturation, a.hue, a.grayscale, a.invert) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        vis.legacy_filter = chain;
        rep.add(Level::说明, who, "filter 里的颜色滤镜（有对比度、饱和度或怀旧）照原样按先后放进「旧版滤镜」，画面照 CSS 公式画；界面里只读，能去掉");
    }
}

pub fn look(style: &[Decl], placed: &Placed, stage: (f64, f64), who: &str, rep: &mut Report) -> (Visual, Crop) {
    let mut vis = Visual { transform: placed.transform.clone(), ..Visual::default() };
    let mut crop = placed.crop.clone();
    if placed.box_wh == (0.0, 0.0) {
        vis.opacity = 0.0;
        return (vis, crop);
    }
    if let Some(v) = css::last(style, "opacity") {
        match css::parse_num_pct(v) {
            Some(o) => vis.opacity = o.clamp(0.0, 1.0),
            None => rep.add(Level::丢失, who, format!("opacity: {v} 读不懂")),
        }
    }
    if let Some(v) = css::last(style, "mix-blend-mode") {
        match blend_of(v) {
            Some(b) => {
                vis.blend = b;
                if v.starts_with("plus-") {
                    rep.add(Level::近似, who, format!("混合模式 {v} 用「叠加（add）」代替"));
                }
            }
            None => rep.add(Level::丢失, who, format!("混合模式 {v} 新版没有")),
        }
    }
    if let Some(v) = css::last(style, "border-radius") {
        let first = v.split_whitespace().next().unwrap_or("0");
        let short = placed.box_wh.0.min(placed.box_wh.1);
        match px_or_pct(first, short, stage) {
            Some(px) => vis.corner_radius = (px / short).clamp(0.0, 0.5),
            None => rep.add(Level::丢失, who, format!("border-radius: {v} 读不懂")),
        }
        if v.split_whitespace().count() > 1 || v.contains('/') {
            rep.add(Level::近似, who, "四个角圆角不一样的，只取了第一个值");
        }
    }
    if let Some(v) = css::last(style, "clip-path").or_else(|| css::last(style, "-webkit-clip-path")) {
        if v != "none" {
            clip_path(v, placed, stage, &mut vis, &mut crop, who, rep);
        }
    }
    if let Some(v) = css::last(style, "filter") {
        filters(v, &mut vis, who, rep);
    }
    if let Some(v) = css::last(style, "--of-lut") {
        let urls: Vec<&str> = css::split_ws(v).into_iter().filter_map(|t| fn_args(t).filter(|(n, _)| *n == "url").map(|x| x.1.trim_matches(|c| c == '"' || c == '\''))).collect();
        if let Some(first) = urls.first() {
            vis.lut = Some((*first).to_string());
            if urls.len() > 1 {
                rep.add(Level::近似, who, format!("--of-lut 写了 {} 个调色文件，新版只能放一个，只带了第一个", urls.len()));
            }
        }
    }
    cutout_beauty(style, &mut vis, who, rep);
    for (k, _) in style {
        let known = HANDLED.contains(&k.as_str()) || k.starts_with("animation") || k.starts_with("--of-") || k.starts_with("--fx-");
        if !known {
            let why = match k.as_str() {
                "transform" | "position" | "margin" | "transition" | "translate" | "scale" => "现版规定片段上不能写这个，本来就不生效",
                _ => "新版没有对应",
            };
            rep.add(Level::丢失, who, format!("样式 {k} 没带过来（{why}）"));
        }
    }
    (vis, crop)
}

fn new_key(old: &str) -> (&'static str, &str) {
    match old {
        "light" => ("beauty", "whiten"),
        "slim" | "eyes" | "jaw" | "chin" | "nose" => ("reshape", old),
        _ => ("beauty", old),
    }
}
const BEAUTY_COLORS: [(&str, &str); 3] = [("--of-beauty-lip-color", "lip_rgb"), ("--of-beauty-blush-color", "blush_rgb"), ("--of-beauty-shadow-color", "shadow_rgb")];
const NO_MESH_NEEDED: [&str; 4] = ["smooth", "light", "slim", "eyes"];
const BEAUTY_NAMES: &[(&str, &str)] = &[
    ("smooth", "磨皮"), ("light", "提亮"), ("warm", "暖肤"), ("rosy", "红润"), ("detail", "细节"), ("even", "匀肤"),
    ("dark_circles", "去黑眼圈"), ("eye_bright", "亮眼"), ("teeth", "白牙"), ("slim", "瘦脸"), ("jaw", "下颌"), ("chin", "下巴"),
    ("eyes", "大眼"), ("nose", "瘦鼻"), ("lip", "口红"), ("blush", "腮红"), ("shadow", "眼影"), ("blemish", "祛痘"), ("highlights", "高光"),
];
const CHROMA_MODE: f64 = 3.0;

fn cutout_beauty(style: &[Decl], vis: &mut Visual, who: &str, rep: &mut Report) {
    let get = |k: &str| css::last(style, k);
    let num = |k: &str| get(k).and_then(css::number);
    let bypass = get("--of-vision-bypass").is_some_and(|v| v.trim() != "0");
    let mut beauty: BTreeMap<String, f64> = BTreeMap::new();
    for (k, v) in style {
        let Some(b) = k.strip_prefix("--of-beauty-") else { continue };
        let key = b.replace('-', "_");
        if key.ends_with("_color") || matches!(key.as_str(), "quality" | "texture" | "protect_glasses") {
            continue;
        }
        match css::number(v) {
            Some(n) => {
                beauty.insert(key, n);
            }
            None => rep.add(Level::丢失, who, format!("美颜参数 {k}: {v} 读不懂")),
        }
    }
    beauty.retain(|_, v| *v != 0.0);
    let on = get("--of-cutout").is_some_and(|v| v.trim() != "0");
    if bypass {
        if on || !beauty.is_empty() {
            rep.add(Level::说明, who, "写了 --of-vision-bypass（显示原片），抠像、美颜没有带过来");
        }
        return;
    }
    if on {
        if num("--of-cutout-mode").unwrap_or(1.0) == CHROMA_MODE {
            let mut key: Vec<(&str, f64)> = vec![("color_rgb", get("--of-cutout-color").and_then(css::parse_color).map_or(65280.0, pack_rgb))];
            for (old, new, k) in [("--of-cutout-key-tolerance", "tolerance", 0.66), ("--of-cutout-key-softness", "softness", 1.0), ("--of-cutout-despill", "spill", 1.0)] {
                if let Some(n) = num(old) {
                    key.push((new, (n * k).clamp(0.0, 1.0)));
                }
            }
            vis.effects.push(effect("chroma_key", &key));
            for (k, name) in [("--of-cutout-edge", "边缘柔和"), ("--of-cutout-shrink", "收缩边缘")] {
                if get(k).is_some() {
                    rep.add(Level::丢失, who, format!("绿幕的「{name}」没带过来（新版绿幕用颜色容差、边缘柔和调）"));
                }
            }
        } else {
            vis.effects.push(effect("cutout", &[("softness", num("--of-cutout-edge").map_or(0.3, |e| e.clamp(0.0, 1.0)))]));
            rep.add(Level::近似, who, "智能抠像带过来了，但人像遮罩要重新算：选中这段，「画面 → 抠像 → 智能抠像」点「开始抠像」（算好之前照原样显示）");
        }
    }
    let all = |name: &str| -> BTreeMap<String, f64> {
        let spec = yunxin_core::fields::EFFECTS.iter().find(|e| e.0 == name).map_or(&[][..], |e| e.2);
        spec.iter().map(|p| (p.0.to_string(), if p.0.ends_with("_rgb") || p.0 == "texture" { p.4 } else { 0.0 })).collect()
    };
    let (mut fx, mut shape) = (all("beauty"), all("reshape"));
    let range = |name: &str, key: &str| yunxin_core::fields::EFFECTS.iter().find(|e| e.0 == name).and_then(|e| e.2.iter().find(|p| p.0 == key)).map(|p| (p.2, p.3));
    let mut mesh = false;
    for (k, v) in &beauty {
        let (to, key) = new_key(k);
        let name = BEAUTY_NAMES.iter().find(|(o, _)| o == k).map_or(k.as_str(), |(_, z)| z);
        match range(to, key) {
            Some((lo, hi)) => {
                (if to == "beauty" { &mut fx } else { &mut shape }).insert(key.to_string(), v.clamp(lo, hi));
                mesh |= !NO_MESH_NEEDED.contains(&k.as_str());
            }
            None => rep.add(Level::丢失, who, format!("美颜的「{name}」没带过来（新版没有这一项）")),
        }
    }
    let colour = beauty.keys().any(|k| new_key(k).0 == "beauty");
    if colour {
        for (old, key) in BEAUTY_COLORS {
            if let Some(c) = get(old).and_then(css::parse_color) {
                fx.insert(key.to_string(), pack_rgb(c));
            }
        }
        if let Some(t) = num("--of-beauty-texture") {
            fx.insert("texture".into(), t.clamp(0.0, 1.0));
        }
        vis.effects.push(EffectRef { name: "beauty".into(), params: fx });
    }
    let shaped = beauty.keys().any(|k| new_key(k).0 == "reshape");
    if shaped {
        vis.effects.push(EffectRef { name: "reshape".into(), params: shape });
    }
    if mesh {
        rep.add(Level::近似, who, "美颜、美型带过来了，但人脸要重新识别（478 点）：选中这段，「画面 → 美颜」点「识别人脸」（识别之前，眼、嘴、妆、皮肤分区和下颌、下巴、瘦鼻不显示）");
    } else if shaped {
        rep.add(Level::近似, who, "美型（瘦脸、大眼）带过来了，但人脸要重新识别：选中这段，「画面 → 美颜 → 美型」点「识别人脸」（识别之前照原样显示）");
    }
    if (colour || shaped) && num("--of-beauty-quality").is_some_and(|q| q >= 0.5) {
        rep.add(Level::近似, who, "现版选的是“精细语义分区”（还认头发、眼镜、手挡脸，含「保护眼镜」）：新版不做这一档（要的人脸分区模型不能商用），按关键点分区画");
    }
}


#[derive(Clone, Debug)]
pub struct Base {
    pub x: f64,
    pub y: f64,
    pub sx: f64,
    pub sy: f64,
    pub rot: f64,
    pub opacity: f64,
    pub adjust: Adjust,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum K {
    Translate,
    Scale,
    Rotate,
    Opacity,
    Brightness,
    Contrast,
    Saturate,
    Blur,
    Hue,
    Grayscale,
    Invert,
}

struct Anim {
    name: String,
    dur: f64,
    delay: f64,
    ease: String,
    fill_back: bool,
    fill_fwd: bool,
    reverse: bool,
}

fn eval_secs(tok: &str, clip_len: f64) -> Option<f64> {
    let t = tok.trim();
    let inner = t.strip_prefix("calc(").and_then(|x| x.strip_suffix(')')).unwrap_or(t);
    let flat = inner.replace("var(--clip-length)", &format!("{clip_len}s"));
    let parts: Vec<&str> = flat.split_whitespace().collect();
    let mut total = css::parse_time(parts.first()?)?;
    let mut i = 1;
    while i < parts.len() {
        let v = css::parse_time(parts.get(i + 1)?)?;
        match parts[i] {
            "+" => total += v,
            "-" => total -= v,
            _ => return None,
        }
        i += 2;
    }
    total.is_finite().then_some(total)
}

fn parse_anims(v: &str, clip_len: f64, who: &str, rep: &mut Report) -> Vec<Anim> {
    let mut out = Vec::new();
    for one in css::split_top(v, ',') {
        let (mut name, mut times, mut ease, mut iter, mut dir, mut fill) = (None, Vec::new(), String::from("ease"), "1".to_string(), "normal", "none");
        for t in css::split_ws(one) {
            if let Some(x) = eval_secs(t, clip_len) {
                times.push(x);
            } else if matches!(t, "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out" | "step-start" | "step-end") || t.starts_with("cubic-bezier(") || t.starts_with("steps(") {
                ease = t.to_string();
            } else if t == "infinite" || css::number(t).is_some() {
                iter = t.to_string();
            } else if matches!(t, "normal" | "reverse" | "alternate" | "alternate-reverse") {
                dir = t;
            } else if matches!(t, "none" | "forwards" | "backwards" | "both") && name.is_some() {
                fill = t;
            } else if matches!(t, "running" | "paused") {
            } else if name.is_none() {
                name = Some(t.to_string());
            }
        }
        let Some(name) = name.filter(|n| n != "none") else { continue };
        if iter != "1" {
            rep.add(Level::丢失, who, format!("动画 {name} 要重复播放（{iter} 次），新版的关键帧表示不了循环，没带过来"));
            continue;
        }
        if dir.starts_with("alternate") {
            rep.add(Level::近似, who, format!("动画 {name} 的 {dir} 方向只播一遍，按正向算"));
        }
        out.push(Anim {
            name,
            dur: times.first().copied().unwrap_or(0.0),
            delay: times.get(1).copied().unwrap_or(0.0),
            ease,
            fill_back: matches!(fill, "backwards" | "both"),
            fill_fwd: matches!(fill, "forwards" | "both"),
            reverse: dir == "reverse",
        });
    }
    out
}

fn ease_of(s: &str, who: &str, rep: &mut Report) -> Ease {
    match s.replace(' ', "").as_str() {
        "linear" => Ease::Linear,
        "ease-in" | "cubic-bezier(0.42,0,1,1)" => Ease::EaseIn,
        "ease-out" | "cubic-bezier(0,0,0.58,1)" => Ease::EaseOut,
        "ease-in-out" | "cubic-bezier(0.42,0,0.58,1)" => Ease::EaseInOut,
        "steps(1,end)" | "step-end" => Ease::Hold,
        other => {
            rep.add(Level::近似, who, format!("缓动 {other} 新版只有 线性/缓入/缓出/缓入缓出/保持 五种，用最接近的「缓入缓出」代替"));
            Ease::EaseInOut
        }
    }
}

fn parse_kval(k: K, v: &str, stage: (f64, f64)) -> Option<[f64; 2]> {
    let toks = css::split_ws(v);
    match k {
        K::Translate => {
            let a = css::parse_len(toks.first()?, stage)?;
            let b = toks.get(1).map_or(Some(0.0), |t| css::parse_len(t, stage))?;
            Some([a, b])
        }
        K::Scale => {
            let a = css::parse_num_pct(toks.first()?)?;
            let b = toks.get(1).map_or(Some(a), |t| css::parse_num_pct(t))?;
            Some([a, b])
        }
        K::Rotate => Some([css::parse_angle(toks.last()?)?, 0.0]),
        K::Opacity => Some([css::parse_num_pct(v)?, 0.0]),
        K::Brightness | K::Contrast | K::Saturate => Some([css::parse_num_pct(v)?, 0.0]),
        K::Blur => Some([css::parse_len(v, (0.0, 0.0))?.max(0.0), 0.0]),
        K::Hue => Some([hue180(css::parse_angle(v)?), 0.0]),
        K::Grayscale | K::Invert => Some([css::parse_num_pct(v)?.clamp(0.0, 1.0), 0.0]),
    }
}

pub fn motion_keys(style: &[Decl], sheet: &Sheet, base: &Base, tm: &TimeMap, stage: (f64, f64), who: &str, rep: &mut Report) -> BTreeMap<Prop, Vec<Keyframe>> {
    let mut out: BTreeMap<Prop, Vec<Keyframe>> = BTreeMap::new();
    let Some(v) = css::last(style, "animation") else { return out };
    for a in parse_anims(&resolve_clip_len(v, tm.len), tm.len, who, rep) {
        let Some(stops) = sheet.keyframes.get(&a.name) else {
            rep.add(Level::丢失, who, format!("动画 {} 在样式里找不到 @keyframes，没带过来", a.name));
            continue;
        };
        let mut series: BTreeMap<K, Vec<(f64, [f64; 2], Ease)>> = BTreeMap::new();
        for st in stops {
            let pct = if a.reverse { 100.0 - st.pct } else { st.pct };
            let ease_txt = css::last(&st.decls, "animation-timing-function").unwrap_or(&a.ease).to_string();
            for (p, val) in &st.decls {
                let k = match p.as_str() {
                    "translate" => K::Translate,
                    "scale" => K::Scale,
                    "rotate" => K::Rotate,
                    "opacity" => K::Opacity,
                    "--fx-brightness" => K::Brightness,
                    "--fx-contrast" => K::Contrast,
                    "--fx-saturate" => K::Saturate,
                    "--fx-blur" => K::Blur,
                    "--fx-hue" => K::Hue,
                    "--fx-grayscale" => K::Grayscale,
                    "--fx-invert" => K::Invert,
                    "animation-timing-function" => continue,
                    other => {
                        rep.add(Level::丢失, who, format!("动画 {} 里改的 {other} 新版的关键帧没有这个属性，没带过来", a.name));
                        continue;
                    }
                };
                match parse_kval(k, val, stage) {
                    Some(x) => {
                        let e = ease_of(&ease_txt, who, rep);
                        series.entry(k).or_default().push((pct, x, e));
                    }
                    None => rep.add(Level::丢失, who, format!("动画 {} 里 {p}: {val} 读不懂，没带过来", a.name)),
                }
            }
        }
        for (k, mut pts) in series {
            pts.sort_by(|x, y| x.0.total_cmp(&y.0));
            let rest = match k {
                K::Translate => [0.0, 0.0],
                K::Scale => [1.0, 1.0],
                K::Rotate => [0.0, 0.0],
                K::Opacity => [1.0, 0.0],
                K::Brightness | K::Contrast | K::Saturate => [1.0, 0.0],
                K::Blur | K::Hue | K::Grayscale | K::Invert => [0.0, 0.0],
            };
            if pts[0].0 > 0.0 && !a.fill_back {
                pts.insert(0, (0.0, rest, Ease::Linear));
            }
            if pts.last().is_some_and(|l| l.0 < 100.0) {
                pts.push((100.0, rest, Ease::Linear));
            }
            let mut keys: Vec<(f64, [f64; 2], Ease)> = Vec::new();
            let mut prev: Option<(f64, [f64; 2], Ease)> = None;
            for (pct, val, e) in &pts {
                let t = a.delay + pct / 100.0 * a.dur;
                if t > tm.len + 1e-6 {
                    if let Some((pt, pv, pe)) = prev {
                        let f = (tm.len - pt) / (t - pt);
                        if f > 1e-6 {
                            keys.push((tm.len, [pv[0] + (val[0] - pv[0]) * f, pv[1] + (val[1] - pv[1]) * f], pe));
                        }
                    }
                    break;
                }
                keys.push((t, *val, *e));
                prev = Some((t, *val, *e));
            }
            if a.delay > 1e-6 && !a.fill_back {
                keys.insert(0, (0.0, rest, Ease::Hold));
            }
            if !a.fill_fwd {
                let end = a.delay + a.dur;
                if end < tm.len - 1e-3 && keys.last().is_some_and(|l| l.1 != rest) {
                    keys.push((end + 0.001, rest, Ease::Hold));
                }
            }
            if tm.reverse {
                rep.add(Level::近似, who, "倒放片段上的关键帧，缓动方向可能跟现版相反");
            }
            let mk = |prop: Prop, f: &dyn Fn(&[f64; 2]) -> f64, out: &mut BTreeMap<Prop, Vec<Keyframe>>, rep: &mut Report| {
                let mut v: Vec<Keyframe> = keys.iter().map(|(t, val, e)| Keyframe { at: us(tm.src(*t)), value: f(val), ease: *e }).collect();
                v.sort_by_key(|k| k.at);
                v.dedup_by_key(|k| k.at);
                if let Some(old) = out.get(&prop) {
                    let (lo, hi) = (v.first().map_or(0, |k| k.at), v.last().map_or(0, |k| k.at));
                    if old.iter().any(|k| k.at > lo && k.at < hi) {
                        rep.add(Level::近似, who, format!("{prop:?} 被几个动画同时改，时间重叠的部分后写的盖掉前面的"));
                    }
                    let mut merged: Vec<Keyframe> = old.iter().filter(|k| k.at <= lo || k.at >= hi).cloned().collect();
                    merged.extend(v);
                    merged.sort_by_key(|k| k.at);
                    merged.dedup_by_key(|k| k.at);
                    v = merged;
                }
                out.insert(prop, v);
            };
            match k {
                K::Translate => {
                    mk(Prop::X, &|v| base.x + v[0], &mut out, rep);
                    mk(Prop::Y, &|v| base.y + v[1], &mut out, rep);
                }
                K::Scale => {
                    mk(Prop::ScaleX, &|v| base.sx * v[0], &mut out, rep);
                    mk(Prop::ScaleY, &|v| base.sy * v[1], &mut out, rep);
                }
                K::Rotate => mk(Prop::Rotation, &|v| base.rot + v[0], &mut out, rep),
                K::Opacity => mk(Prop::Opacity, &|v| base.opacity * v[0], &mut out, rep),
                K::Brightness => mk(Prop::Brightness, &|v| (base.adjust.brightness + v[0] - 1.0).clamp(-1.0, 1.0), &mut out, rep),
                K::Contrast => mk(Prop::Contrast, &|v| (base.adjust.contrast + v[0] - 1.0).clamp(-1.0, 1.0), &mut out, rep),
                K::Saturate => mk(Prop::Saturation, &|v| (base.adjust.saturation + v[0] - 1.0).clamp(-1.0, 1.0), &mut out, rep),
                K::Blur => mk(Prop::Blur, &|v| v[0], &mut out, rep),
                K::Hue => mk(Prop::Hue, &|v| v[0], &mut out, rep),
                K::Grayscale => mk(Prop::Grayscale, &|v| v[0], &mut out, rep),
                K::Invert => mk(Prop::Invert, &|v| v[0], &mut out, rep),
            }
        }
    }
    out
}

fn resolve_clip_len(v: &str, len: f64) -> String {
    v.replace("var(--clip-length)", &format!("{len}s"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::parse_decls;

    #[test]
    fn 盒子_cover_裁剪() {
        let mut rep = Report::default();
        let st = parse_decls("left: 0px; top: 0px; width: 1080px; height: 540px; object-fit: cover");
        let p = placement(&st, (1080.0, 1920.0), Some((1920.0, 1080.0)), false, "t", &mut rep);
        assert!((p.crop.left + p.crop.right) < 1e-9);
        assert!(p.crop.top > 0.0 && (p.crop.top - p.crop.bottom).abs() < 1e-9);
        assert!((p.transform.y - (-690.0)).abs() < 1e-6, "{}", p.transform.y);
    }

    fn effects_of(css: &str) -> (Visual, Report) {
        let mut rep = Report::default();
        let mut vis = Visual::default();
        cutout_beauty(&parse_decls(css), &mut vis, "片段", &mut rep);
        (vis, rep)
    }

    fn lost(rep: &Report) -> Vec<String> {
        rep.items.iter().filter(|i| i.level == Level::丢失).map(|i| i.msg.clone()).collect()
    }

    #[test]
    fn 绿幕变色度抠图() {
        let (vis, rep) = effects_of("--of-cutout: 1; --of-cutout-mode: 3; --of-cutout-color: #0000ff; --of-cutout-key-tolerance: .5; --of-cutout-key-softness: .2; --of-cutout-despill: .35");
        assert_eq!(vis.effects.len(), 1);
        let e = &vis.effects[0];
        assert_eq!(e.name, "chroma_key");
        assert_eq!(e.params["color_rgb"], 255.0);
        assert!((e.params["tolerance"] - 0.33).abs() < 1e-9);
        assert_eq!((e.params["softness"], e.params["spill"]), (0.2, 0.35));
        assert!(lost(&rep).is_empty(), "{:?}", rep.items);
        let (vis, rep) = effects_of("--of-cutout: 1; --of-cutout-mode: 3; --of-cutout-edge: .4");
        assert_eq!(vis.effects[0].params.len(), 1);
        assert_eq!(vis.effects[0].params["color_rgb"], 65280.0);
        assert!(lost(&rep)[0].contains("边缘柔和"), "{:?}", rep.items);
    }

    #[test]
    fn 智能抠像带过来_说要重新算() {
        for css in ["--of-cutout: 1", "--of-cutout: 1; --of-cutout-mode: 0", "--of-cutout: 1; --of-cutout-mode: 4; --of-cutout-edge: .6"] {
            let (vis, rep) = effects_of(css);
            assert_eq!(vis.effects.len(), 1, "{css}");
            assert_eq!(vis.effects[0].name, "cutout");
            assert_eq!(vis.effects[0].params["softness"], if css.contains("edge") { 0.6 } else { 0.3 });
            assert!(lost(&rep).is_empty(), "{css}");
            assert!(rep.items.iter().any(|i| i.msg.contains("智能抠像") && i.msg.contains("重新算")), "{css}");
        }
        assert!(effects_of("--of-cutout: 0; --of-cutout-mode: 1").0.effects.is_empty());
    }

    #[test]
    fn 美颜十九项全带过来() {
        let (vis, rep) = effects_of("--of-beauty-smooth: .4; --of-beauty-light: .16; --of-beauty-rosy: .1; --of-beauty-dark-circles: .3; --of-beauty-slim: .12; --of-beauty-nose: .3; --of-beauty-lip: .45; --of-beauty-lip-color: #ff0066; --of-beauty-blemish: 0; --of-beauty-warm: -.4; --of-beauty-chin: -.5; --of-beauty-texture: .3; --of-beauty-quality: 1");
        assert_eq!(vis.effects.len(), 2);
        let b = &vis.effects[0];
        assert_eq!(b.name, "beauty");
        let g = |k: &str| b.params[k];
        assert_eq!((g("smooth"), g("whiten"), g("rosy"), g("dark_circles"), g("lip"), g("warm"), g("texture")), (0.4, 0.16, 0.1, 0.3, 0.45, -0.4, 0.3));
        assert_eq!((g("lip_rgb"), g("blush_rgb")), (0xff0066 as f64, 0xc45970 as f64), "写了的颜色照搬，没写的按默认（跟现版一样）");
        assert_eq!((g("sharpen"), g("blemish"), g("teeth")), (0.0, 0.0, 0.0), "没开的写 0，不按新版默认多出来");
        let s = &vis.effects[1];
        assert_eq!((s.name.as_str(), s.params["slim"], s.params["nose"], s.params["chin"], s.params["eyes"]), ("reshape", 0.12, 0.3, -0.5, 0.0));
        assert!(lost(&rep).is_empty(), "{:?}", lost(&rep));
        assert!(rep.items.iter().any(|i| i.level == Level::近似 && i.msg.contains("识别人脸") && i.msg.contains("478 点")));
        assert!(rep.items.iter().any(|i| i.msg.contains("精细语义分区") && i.msg.contains("保护眼镜")));
        let (vis, rep) = effects_of("--of-beauty-smooth: .3; --of-beauty-slim: .2");
        assert_eq!(vis.effects.len(), 2);
        assert!(rep.items.iter().any(|i| i.msg.contains("美型（瘦脸、大眼）带过来了")) && !rep.items.iter().any(|i| i.msg.contains("478")));
        let (vis, rep) = effects_of("--of-beauty-texture: .6");
        assert!(vis.effects.is_empty() && rep.items.is_empty());
        assert_eq!(BEAUTY_NAMES.len(), 19);
        for (k, _) in BEAUTY_NAMES {
            let (to, key) = new_key(k);
            assert!(yunxin_core::fields::EFFECTS.iter().any(|e| e.0 == to && e.2.iter().any(|p| p.0 == key)), "{k}");
        }
    }

    #[test]
    fn 动画变关键帧() {
        let sheet = crate::css::parse_sheet("@keyframes k { from { opacity: 0 } to { opacity: 1 } }");
        let st = parse_decls("animation: k 1s ease-out both");
        let base = Base { x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, adjust: Adjust::default() };
        let tm = TimeMap { src_in: 10.0, src_out: 14.0, speed: 2.0, reverse: false, len: 2.0 };
        let mut rep = Report::default();
        let k = motion_keys(&st, &sheet, &base, &tm, (1080.0, 1920.0), "t", &mut rep);
        let o = &k[&Prop::Opacity];
        assert_eq!(o.len(), 2);
        assert_eq!(o[0].at, 10_000_000);
        assert_eq!(o[1].at, 12_000_000);
        assert_eq!(o[0].ease, Ease::EaseOut);
    }

    #[test]
    fn 旧滤镜进调节() {
        let mut v = Visual::default();
        let mut rep = Report::default();
        filters("blur(6px) hue-rotate(270deg) grayscale(50%) invert(1.4) drop-shadow(0 0 8px #fff)", &mut v, "t", &mut rep);
        assert!(v.effects.is_empty(), "不许再写画不出来的片段效果：{:?}", v.effects);
        assert_eq!(v.adjust.blur, 6.0);
        assert_eq!(v.adjust.hue, -90.0);
        assert_eq!((v.adjust.grayscale, v.adjust.invert), (0.5, 1.0));
        assert!(v.legacy_filter.is_empty(), "没有对比度、饱和度、怀旧就照旧进调节（滑块能改）");
        assert!(rep.items.iter().all(|i| i.level != Level::丢失), "{:?}", rep.items);
        let (mut v, mut rep) = (Visual::default(), Report::default());
        filters("blur(6px) hue-rotate(270deg) grayscale(50%) invert(1.4) sepia(0.4)", &mut v, "t", &mut rep);
        let want: Vec<(String, f64)> = [("hue-rotate", 270.0), ("grayscale", 0.5), ("invert", 1.4), ("sepia", 0.4)].iter().map(|(n, a)| (n.to_string(), *a)).collect();
        assert_eq!(v.legacy_filter, want);
        assert_eq!((v.adjust.hue, v.adjust.grayscale, v.adjust.invert, v.adjust.blur), (0.0, 0.0, 0.0, 6.0));
        assert!(rep.items.iter().all(|i| i.level != Level::丢失), "{:?}", rep.items);
        assert_eq!((hue180(180.0), hue180(-190.0), hue180(30.0)), (-180.0, 170.0, 30.0));
    }

    #[test]
    fn 发光半径单独读() {
        assert_eq!(glow_radius(&parse_decls("filter: brightness(1.1) drop-shadow(0 0 12px rgb(255 255 255 / .85))")), Some(12.0));
        assert_eq!(glow_radius(&parse_decls("filter: blur(3px)")), None);
        assert_eq!(glow_radius(&parse_decls("opacity: .5")), None);
    }

    #[test]
    fn 动画里的旧滤镜变量变关键帧() {
        let sheet = crate::css::parse_sheet("@keyframes f { from { --fx-blur: 0px; --fx-hue: 0deg; --fx-grayscale: 0; --fx-invert: 0% } to { --fx-blur: 8px; --fx-hue: 200deg; --fx-grayscale: 1; --fx-invert: 50% } }");
        let st = parse_decls("animation: f 1s linear both");
        let base = Base { x: 0.0, y: 0.0, sx: 1.0, sy: 1.0, rot: 0.0, opacity: 1.0, adjust: Adjust::default() };
        let tm = TimeMap { src_in: 0.0, src_out: 2.0, speed: 1.0, reverse: false, len: 2.0 };
        let mut rep = Report::default();
        let k = motion_keys(&st, &sheet, &base, &tm, (1080.0, 1920.0), "t", &mut rep);
        let last = |p: Prop| k[&p].iter().find(|x| x.at == 1_000_000).map(|x| x.value);
        assert_eq!(last(Prop::Blur), Some(8.0));
        assert_eq!(last(Prop::Hue), Some(-160.0));
        assert_eq!((last(Prop::Grayscale), last(Prop::Invert)), (Some(1.0), Some(0.5)));
        assert!(rep.items.iter().all(|i| i.level != Level::丢失), "{:?}", rep.items);
    }

    #[test]
    fn 滤镜和延迟式() {
        let mut v = Visual::default();
        let mut rep = Report::default();
        filters("brightness(1.2) blur(var(--fx-blur, 4px)) contrast(80%)", &mut v, "t", &mut rep);
        assert_eq!(v.legacy_filter, [("brightness".to_string(), 1.2), ("contrast".to_string(), 0.8)]);
        assert!(v.adjust.brightness == 0.0 && v.adjust.contrast == 0.0);
        assert!(v.effects.is_empty());
        assert_eq!(v.adjust.blur, 4.0);
        assert!((eval_secs("calc(var(--clip-length) - .6s)", 4.2).unwrap() - 3.6).abs() < 1e-9);
    }
}
