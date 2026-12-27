
use crate::frame::{BorderR, Content, FillR, FilterR, Geom, Layer, PaintR, ShadowR, Shape2, ShapeR, TextR};
use std::collections::HashMap;
use std::fmt::Write as _;

pub trait SvgFonts {
    fn family(&self, key: &str, weight: u16) -> (String, u16);
}


pub struct Svg<'a> {
    defs: String,
    body: String,
    n: usize,
    fonts: Option<&'a dyn SvgFonts>,
    pub media: HashMap<usize, String>,
    pub placeholder: Vec<[u8; 4]>,
    pub frames: HashMap<usize, (crate::instance::Framing, [f32; 2])>,
}

fn hex(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}
fn alpha(c: [u8; 4]) -> f32 {
    c[3] as f32 / 255.0
}
pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: &[[f32; 2]; 4]) -> String {
    let [tl, tr, br, bl] = *r;
    let (w, h) = (w.max(0.0), h.max(0.0));
    format!(
        "M{} {}H{}A{} {} 0 0 1 {} {}V{}A{} {} 0 0 1 {} {}H{}A{} {} 0 0 1 {} {}V{}A{} {} 0 0 1 {} {}Z",
        x + tl[0], y, x + w - tr[0], tr[0], tr[1], x + w, y + tr[1], y + h - br[1], br[0], br[1], x + w - br[0], y + h, x + bl[0], bl[0], bl[1], x, y + h - bl[1], y + tl[1], tl[0], tl[1], x + tl[0], y
    )
}

fn grow(r: &[[f32; 2]; 4], d: f32) -> [[f32; 2]; 4] {
    r.map(|[a, b]| if a > 0.0 || b > 0.0 { [(a + d).max(0.0), (b + d).max(0.0)] } else { [0.0, 0.0] })
}

impl<'a> Svg<'a> {
    pub fn new(fonts: &'a dyn SvgFonts) -> Svg<'a> {
        Svg { defs: String::new(), body: String::new(), n: 0, fonts: Some(fonts), media: HashMap::new(), placeholder: vec![], frames: HashMap::new() }
    }
    pub fn bare() -> Svg<'a> {
        Svg { defs: String::new(), body: String::new(), n: 0, fonts: None, media: HashMap::new(), placeholder: vec![], frames: HashMap::new() }
    }
    fn id(&mut self, p: &str) -> String {
        self.n += 1;
        format!("{p}{}", self.n)
    }

    fn paint(&mut self, p: &PaintR, ox: f32, oy: f32) -> String {
        let stops = |s: &[(f32, [u8; 4])]| s.iter().map(|(o, c)| format!("<stop offset=\"{o}\" stop-color=\"{}\" stop-opacity=\"{}\"/>", hex(*c), alpha(*c))).collect::<String>();
        match p {
            PaintR::Solid(c) => format!("fill=\"{}\" fill-opacity=\"{}\"", hex(*c), alpha(*c)),
            PaintR::Linear { p0, p1, stops: s, repeat } => {
                let id = self.id("g");
                let (s, p0, p1) = norm_repeat(s, *p0, *p1, *repeat);
                let _ = write!(self.defs, "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" spreadMethod=\"{}\">{}</linearGradient>", p0[0] + ox, p0[1] + oy, p1[0] + ox, p1[1] + oy, if *repeat { "repeat" } else { "pad" }, stops(&s));
                format!("fill=\"url(#{id})\"")
            }
            PaintR::Radial { c, r, stops: s, repeat } => {
                let id = self.id("g");
                let k = r[1] / r[0].max(1e-6);
                let (cx, cy) = (c[0] + ox, c[1] + oy);
                let _ = write!(
                    self.defs,
                    "<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{cx}\" cy=\"{cy}\" r=\"{}\" gradientTransform=\"translate({cx} {cy}) scale(1 {k}) translate({} {})\" spreadMethod=\"{}\">{}</radialGradient>",
                    r[0],
                    -cx,
                    -cy,
                    if *repeat { "repeat" } else { "pad" },
                    stops(s)
                );
                format!("fill=\"url(#{id})\"")
            }
            PaintR::Conic { .. } => {
                "fill=\"none\"".into()
            }
        }
    }

    fn fill(&mut self, f: &FillR, w: f32, h: f32) {
        let [fx, fy, fw, fh] = f.rect;
        if fw <= 0.0 || fh <= 0.0 {
            return;
        }
        if let PaintR::Conic { c, from, stops, repeat } = &f.paint {
            let period = if *repeat { stops.last().map(|s| s.0).unwrap_or(1.0) - stops.first().map(|s| s.0).unwrap_or(0.0) } else { 1.0 };
            let rr = (fw * fw + fh * fh).sqrt();
            let steps = 720;
            let mut out = String::new();
            for i in 0..steps {
                let a0 = i as f32 / steps as f32;
                let a1 = (i + 1) as f32 / steps as f32;
                let u = if *repeat && period > 0.0 { (a0 + 0.5 / steps as f32) % period } else { a0 };
                let col = sample_stops(stops, u);
                if col[3] == 0 {
                    continue;
                }
                let ang = |a: f32| (from + a * 360.0 - 90.0).to_radians();
                let (x0, y0) = (fx + c[0] + rr * ang(a0).cos(), fy + c[1] + rr * ang(a0).sin());
                let (x1, y1) = (fx + c[0] + rr * ang(a1 + 0.0005).cos(), fy + c[1] + rr * ang(a1 + 0.0005).sin());
                let _ = write!(out, "<path d=\"M{} {}L{x0} {y0}L{x1} {y1}Z\" fill=\"{}\" fill-opacity=\"{}\"/>", fx + c[0], fy + c[1], hex(col), alpha(col));
            }
            self.body += &out;
            return;
        }
        if f.tile {
            let id = self.id("p");
            let paint = self.paint(&f.paint, 0.0, 0.0);
            let _ = write!(self.defs, "<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"{fx}\" y=\"{fy}\" width=\"{fw}\" height=\"{fh}\"><rect width=\"{fw}\" height=\"{fh}\" {paint}/></pattern>");
            let _ = write!(self.body, "<rect width=\"{w}\" height=\"{h}\" fill=\"url(#{id})\"/>");
        } else {
            let paint = self.paint(&f.paint, fx, fy);
            let _ = write!(self.body, "<rect x=\"{fx}\" y=\"{fy}\" width=\"{fw}\" height=\"{fh}\" {paint}/>");
        }
    }

    fn filter_def(&mut self, fs: &[FilterR]) -> Option<String> {
        if fs.is_empty() {
            return None;
        }
        let id = self.id("f");
        let mut s = format!("<filter id=\"{id}\" x=\"-60%\" y=\"-60%\" width=\"220%\" height=\"220%\" color-interpolation-filters=\"sRGB\">");
        for f in fs {
            match f {
                FilterR::Blur(r) => {
                    let _ = write!(s, "<feGaussianBlur stdDeviation=\"{r}\"/>");
                }
                FilterR::DropShadow(d) => {
                    let _ = write!(s, "<feDropShadow dx=\"{}\" dy=\"{}\" stdDeviation=\"{}\" flood-color=\"{}\" flood-opacity=\"{}\"/>", d.x, d.y, d.blur / 2.0, hex(d.color), alpha(d.color));
                }
                FilterR::Saturate(v) => {
                    let _ = write!(s, "<feColorMatrix type=\"saturate\" values=\"{v}\"/>");
                }
                FilterR::Grayscale(v) => {
                    let _ = write!(s, "<feColorMatrix type=\"saturate\" values=\"{}\"/>", 1.0 - v);
                }
                FilterR::Brightness(v) => {
                    let _ = write!(s, "<feComponentTransfer><feFuncR type=\"linear\" slope=\"{v}\"/><feFuncG type=\"linear\" slope=\"{v}\"/><feFuncB type=\"linear\" slope=\"{v}\"/></feComponentTransfer>");
                }
            }
        }
        s += "</filter>";
        self.defs += &s;
        Some(id)
    }

    fn placeholder_art(&mut self, clip: &str, d: &str, [x, y, w, h]: [f32; 4]) {
        let c = |i: usize, dflt: [u8; 4]| self.placeholder.get(i).copied().unwrap_or(dflt);
        let (bg, big, light) = (c(0, [0xe9, 0xe2, 0xd6, 255]), c(1, [0xd8, 0xcd, 0xbb, 255]), c(2, [0xf6, 0xf1, 0xe7, 255]));
        let vmax = w.max(h) / 100.0;
        let g = self.id("g");
        let _ = write!(self.defs, "<linearGradient id=\"{g}\" x1=\"0.329\" y1=\"0.03\" x2=\"0.671\" y2=\"0.97\"><stop offset=\"0\" stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/></linearGradient>", hex(light), hex(big));
        let a = 65.0 * vmax;
        let b = 35.0 * vmax;
        let r = 17.0 * vmax;
        let _ = write!(
            self.body,
            "<g clip-path=\"url(#{clip})\"><path d=\"{d}\" fill=\"{}\"/><circle cx=\"{}\" cy=\"{}\" r=\"{a}\" fill=\"{}\"/><circle cx=\"{}\" cy=\"{}\" r=\"{b}\" fill=\"url(#{g})\"/><circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-opacity=\"0.8\"/></g>",
            hex(bg),
            x - 0.3 * w + a,
            y + 0.46 * h + a,
            hex(big),
            x + w + 18.0 * vmax - b,
            y - 22.0 * vmax + b,
            x + 0.12 * w + r,
            y + 0.24 * h + r,
            r - 0.175 * vmax,
            hex(light),
            0.35 * vmax
        );
    }

    fn clip_def(&mut self, d: &str) -> String {
        let id = self.id("c");
        let _ = write!(self.defs, "<clipPath id=\"{id}\"><path d=\"{d}\"/></clipPath>");
        id
    }

    fn shape2(s: &Shape2) -> String {
        match s {
            Shape2::Rect { rect: [x, y, w, h], r } => rrect(*x, *y, *w, *h, &[[*r, *r]; 4]),
            Shape2::Circle { c, r } => format!("M{} {}a{r} {r} 0 1 0 {} 0a{r} {r} 0 1 0 {} 0Z", c[0] - r, c[1], 2.0 * r, -2.0 * r),
            Shape2::Polygon(p) => {
                let mut d = String::new();
                for (i, q) in p.iter().enumerate() {
                    let _ = write!(d, "{}{} {}", if i == 0 { "M" } else { "L" }, q[0], q[1]);
                }
                d + "Z"
            }
            Shape2::Path(d) => d.clone(),
        }
    }

    pub fn layer(&mut self, l: &Layer) -> bool {
        if l.opacity <= 0.001 {
            return false;
        }
        let (body0, defs0, n0) = (self.body.len(), self.defs.len(), self.n);
        let mut drew = !l.fills.is_empty() || !l.shadows.is_empty() || l.border.is_some() || l.outline.is_some() || !matches!(l.content, Content::None);
        let m = l.m;
        let mut attrs = format!("transform=\"matrix({} {} {} {} {} {})\"", m[0], m[1], m[2], m[3], m[4], m[5]);
        if l.opacity < 1.0 {
            let _ = write!(attrs, " opacity=\"{}\"", l.opacity);
        }
        if let Some(f) = self.filter_def(&l.filters) {
            let _ = write!(attrs, " filter=\"url(#{f})\"");
        }
        if let Some(c) = &l.clip {
            let d = Self::shape2(c);
            let id = self.clip_def(&d);
            let _ = write!(attrs, " clip-path=\"url(#{id})\"");
        }
        if !l.mask.is_empty() {
            let id = self.id("m");
            let saved = std::mem::take(&mut self.body);
            for f in l.mask.iter().rev() {
                self.fill(f, l.w, l.h);
            }
            let inner = std::mem::replace(&mut self.body, saved);
            let _ = write!(self.defs, "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" style=\"mask-type:alpha\">{inner}</mask>", l.w, l.h);
            let _ = write!(attrs, " mask=\"url(#{id})\"");
        }
        if let Some(b) = &l.blend {
            let _ = write!(attrs, " style=\"mix-blend-mode:{b}\"");
        }
        let _ = write!(self.body, "<g {attrs}>");
        let (w, h) = (l.w, l.h);
        let shape = rrect(0.0, 0.0, w, h, &l.radius);
        for s in l.shadows.iter().filter(|s| !s.inset) {
            self.box_shadow(s, w, h, &l.radius);
        }
        if !l.fills.is_empty() {
            let id = self.clip_def(&shape);
            let _ = write!(self.body, "<g clip-path=\"url(#{id})\">");
            for f in l.fills.iter().rev() {
                self.fill(f, w, h);
            }
            self.body += "</g>";
        }
        let insets: Vec<&ShadowR> = l.shadows.iter().filter(|s| s.inset).collect();
        if !insets.is_empty() {
            let id = self.clip_def(&shape);
            let _ = write!(self.body, "<g clip-path=\"url(#{id})\">");
            for s in insets.iter().rev() {
                let inner = rrect(s.x + s.spread, s.y + s.spread, w - 2.0 * s.spread, h - 2.0 * s.spread, &grow(&l.radius, -s.spread));
                let f = if s.blur > 0.0 { self.filter_def(&[FilterR::Blur(s.blur / 2.0)]).map(|f| format!(" filter=\"url(#{f})\"")).unwrap_or_default() } else { String::new() };
                let _ = write!(self.body, "<path d=\"M-2000 -2000H{}V{}H-2000Z {inner}\" fill-rule=\"evenodd\" fill=\"{}\" fill-opacity=\"{}\"{f}/>", w + 2000.0, h + 2000.0, hex(s.color), alpha(s.color));
            }
            self.body += "</g>";
        }
        match &l.content {
            Content::Text(t) => self.text(t),
            Content::Shape(s) => self.shape(s),
            Content::Media { slot, rect: [x, y, mw, mh], radius, .. } => {
                let d = rrect(*x, *y, *mw, *mh, radius);
                let id = self.clip_def(&d);
                match self.media.get(slot) {
                    Some(p) => {
                        let ([ix, iy, iw, ih], fit) = match self.frames.get(slot) {
                            Some((f, [w, h])) => (f.place([*x, *y, *mw, *mh], *w, *h), "none"),
                            None => ([*x, *y, *mw, *mh], "xMidYMid slice"),
                        };
                        let _ = write!(self.body, "<image href=\"{}\" x=\"{ix}\" y=\"{iy}\" width=\"{iw}\" height=\"{ih}\" preserveAspectRatio=\"{fit}\" clip-path=\"url(#{id})\"/>", esc(p));
                    }
                    None => self.placeholder_art(&id, &d, [*x, *y, *mw, *mh]),
                }
            }
            Content::Sticker { .. } | Content::None => {}
        }
        if let Some(b) = &l.border {
            self.border(b, w, h, &l.radius);
        }
        if let Some(o) = &l.outline {
            let k = o.width[0];
            let _ = write!(self.body, "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{k}\"/>", rrect(-k / 2.0, -k / 2.0, w + k, h + k, &grow(&l.radius, k / 2.0)), hex(o.color), alpha(o.color));
        }
        if l.clip_children {
            let id = self.clip_def(&shape);
            let _ = write!(self.body, "<g clip-path=\"url(#{id})\">");
        }
        for k in &l.kids {
            drew |= self.layer(k);
        }
        if l.clip_children {
            self.body += "</g>";
        }
        self.body += "</g>";
        if !drew {
            self.body.truncate(body0);
            self.defs.truncate(defs0);
            self.n = n0;
        }
        drew
    }

    fn box_shadow(&mut self, s: &ShadowR, w: f32, h: f32, r: &[[f32; 2]; 4]) {
        let d = rrect(s.x - s.spread, s.y - s.spread, w + 2.0 * s.spread, h + 2.0 * s.spread, &grow(r, s.spread));
        let f = if s.blur > 0.0 { self.filter_def(&[FilterR::Blur(s.blur / 2.0)]).map(|f| format!(" filter=\"url(#{f})\"")).unwrap_or_default() } else { String::new() };
        let hole = rrect(0.0, 0.0, w, h, r);
        let id = self.id("c");
        let _ = write!(self.defs, "<clipPath id=\"{id}\"><path d=\"M-4000 -4000H{}V{}H-4000Z {hole}\" clip-rule=\"evenodd\"/></clipPath>", w + 4000.0, h + 4000.0);
        let _ = write!(self.body, "<g clip-path=\"url(#{id})\"><path d=\"{d}\" fill=\"{}\" fill-opacity=\"{}\"{f}/></g>", hex(s.color), alpha(s.color));
    }

    fn border(&mut self, b: &BorderR, w: f32, h: f32, r: &[[f32; 2]; 4]) {
        let [t, rt, bt, lf] = b.width;
        let dash = if b.dashed { format!(" stroke-dasharray=\"{} {}\"", t.max(lf) * 3.0, t.max(lf) * 3.0) } else { String::new() };
        if t == rt && t == bt && t == lf {
            let k = t;
            let d = rrect(k / 2.0, k / 2.0, w - k, h - k, &grow(r, -k / 2.0));
            let _ = write!(self.body, "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{k}\"{dash}/>", hex(b.color), alpha(b.color));
        } else {
            for (k, d) in [(t, format!("M0 {}H{w}", t / 2.0)), (rt, format!("M{} 0V{h}", w - rt / 2.0)), (bt, format!("M0 {}H{w}", h - bt / 2.0)), (lf, format!("M{} 0V{h}", lf / 2.0))] {
                if k > 0.0 {
                    let _ = write!(self.body, "<path d=\"{d}\" fill=\"none\" stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{k}\"{dash}/>", hex(b.color), alpha(b.color));
                }
            }
        }
    }

    fn text(&mut self, t: &TextR) {
        let Some(fonts) = self.fonts else { return };
        let (family, weight) = fonts.family(&t.font, t.weight);
        let common = format!("font-family=\"{}\" font-size=\"{}\" font-weight=\"{weight}\" letter-spacing=\"{}\"", esc(&family), t.size, t.spacing);
        for s in &t.shadows {
            let f = if s.blur > 0.0 { self.filter_def(&[FilterR::Blur(s.blur / 2.0)]).map(|f| format!(" filter=\"url(#{f})\"")).unwrap_or_default() } else { String::new() };
            let _ = write!(self.body, "<g{f}>");
            for (txt, x, y) in &t.runs {
                let _ = write!(self.body, "<text x=\"{}\" y=\"{}\" {common} fill=\"{}\" fill-opacity=\"{}\" xml:space=\"preserve\">{}</text>", x + s.x, y + s.y, hex(s.color), alpha(s.color), esc(txt));
            }
            self.body += "</g>";
        }
        let fill = self.paint(&t.fill, 0.0, 0.0);
        let fake = if t.weight >= 600 && weight + 250 <= t.weight && t.stroke.is_none() {
            match t.fill {
                PaintR::Solid(c) if c[3] > 0 => Some((t.size * 0.035, c)),
                _ => None,
            }
        } else {
            None
        };
        let stroke = t.stroke.or(fake).map(|(w, c)| format!(" stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{w}\" stroke-linejoin=\"round\"{}", hex(c), alpha(c), if t.stroke_under || fake.is_some() { " paint-order=\"stroke\"" } else { "" })).unwrap_or_default();
        for (txt, x, y) in &t.runs {
            let _ = write!(self.body, "<text x=\"{x}\" y=\"{y}\" {common} {fill}{stroke} xml:space=\"preserve\">{}</text>", esc(txt));
        }
    }

    fn shape(&mut self, s: &ShapeR) {
        let fill = match &s.fill {
            Some(p) => self.paint(p, 0.0, 0.0),
            None => "fill=\"none\"".into(),
        };
        let stroke = s
            .stroke
            .as_ref()
            .map(|st| {
                let mut a = format!(" stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{}\"", hex(st.color), alpha(st.color), st.width);
                if !st.dash.is_empty() {
                    let _ = write!(a, " stroke-dasharray=\"{}\"", st.dash.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" "));
                }
                if !st.cap.is_empty() {
                    let _ = write!(a, " stroke-linecap=\"{}\"", st.cap);
                }
                if !st.join.is_empty() {
                    let _ = write!(a, " stroke-linejoin=\"{}\"", st.join);
                }
                if st.under {
                    a += " paint-order=\"stroke\"";
                }
                a
            })
            .unwrap_or_default();
        let el = match &s.geom {
            Geom::Path(d) => format!("<path d=\"{d}\""),
            Geom::Circle([cx, cy, r]) => format!("<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\""),
            Geom::Ellipse([cx, cy, rx, ry]) => format!("<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" ry=\"{ry}\""),
            Geom::Rect([x, y, w, h, rx]) => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{rx}\""),
            Geom::Polygon(p) => format!("<polygon points=\"{}\"", p.iter().map(|q| format!("{},{}", q[0], q[1])).collect::<Vec<_>>().join(" ")),
        };
        let _ = write!(self.body, "{el} {fill}{stroke}/>");
    }

    pub fn finish(self, w: f32, h: f32, out_w: u32, out_h: u32) -> String {
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{out_w}\" height=\"{out_h}\" viewBox=\"0 0 {w} {h}\"><defs>{}</defs>{}</svg>", self.defs, self.body)
    }
}

fn sample_stops(s: &[(f32, [u8; 4])], u: f32) -> [u8; 4] {
    if s.is_empty() {
        return [0; 4];
    }
    if u <= s[0].0 {
        return s[0].1;
    }
    for w in s.windows(2) {
        if u <= w[1].0 {
            let k = if w[1].0 > w[0].0 { (u - w[0].0) / (w[1].0 - w[0].0) } else { 1.0 };
            let m = |i: usize| (w[0].1[i] as f32 + (w[1].1[i] as f32 - w[0].1[i] as f32) * k).round() as u8;
            return [m(0), m(1), m(2), m(3)];
        }
    }
    s[s.len() - 1].1
}

type Stops = Vec<(f32, [u8; 4])>;

fn norm_repeat(s: &[(f32, [u8; 4])], p0: [f32; 2], p1: [f32; 2], repeat: bool) -> (Stops, [f32; 2], [f32; 2]) {
    if !repeat || s.len() < 2 {
        return (s.to_vec(), p0, p1);
    }
    let (a, b) = (s[0].0, s[s.len() - 1].0);
    let span = (b - a).max(1e-6);
    let q0 = [p0[0] + (p1[0] - p0[0]) * a, p0[1] + (p1[1] - p0[1]) * a];
    let q1 = [p0[0] + (p1[0] - p0[0]) * b, p0[1] + (p1[1] - p0[1]) * b];
    (s.iter().map(|(o, c)| ((o - a) / span, *c)).collect(), q0, q1)
}
