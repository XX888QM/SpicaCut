
use super::kit::{back, clamp, ein, io, out, out2, p, sampled};
use super::pages::V;
use crate::layout::{layout, Approx, Ctx, Placed};
use crate::model::{At, Anim, ClipShape, Color, Key, Kind, Len, Node, Props, TextStyle};

const REM: f32 = 100.0;
const RATE: f32 = 30.0;

pub fn has(n: &Node, cls: &str) -> bool {
    n.class.split_whitespace().any(|c| c == cls)
}

pub fn paths(n: &Node, cls: &str) -> Vec<Vec<usize>> {
    fn go(n: &Node, cls: &str, at: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if has(n, cls) {
            out.push(at.clone());
        }
        for (i, c) in n.children.iter().enumerate() {
            at.push(i);
            go(c, cls, at, out);
            at.pop();
        }
    }
    let mut out = Vec::new();
    go(n, cls, &mut vec![], &mut out);
    out
}

pub fn at_mut<'a>(n: &'a mut Node, path: &[usize]) -> &'a mut Node {
    path.iter().fold(n, |n, i| &mut n.children[*i])
}

fn each(root: &mut Node, cls: &str, mut f: impl FnMut(usize, &mut Node)) {
    for (i, pth) in paths(root, cls).iter().enumerate() {
        f(i, at_mut(root, pth));
    }
}

fn over(name: &str, len: f32, f: impl Fn(f32) -> Props) -> Anim {
    let n = ((len * RATE).ceil() as usize).max(2);
    sampled(name, At::default(), len as f64, n, |u| f(u * len))
}

fn linear(name: &str, a: Props, b: Props) -> Anim {
    let mut x = sampled(name, At::default(), 60.0, 1, |u| if u < 0.5 { a.clone() } else { b.clone() });
    x.hold_after = true;
    x
}

fn tr(x: f32, y: f32) -> Option<[Len; 2]> {
    Some([Len::px(x), Len::px(y)])
}

fn sizes<'a>(root: &'a Node) -> Placed<'a> {
    let stage = (root.layout.width.map_or(1080.0, |w| w.px), root.layout.height.map_or(1920.0, |h| h.px));
    let ctx = Ctx { stage, measure: &Approx, font: "hei".into() };
    layout(root, stage, &ctx)
}

fn placed_at<'p, 'a>(p: &'p Placed<'a>, path: &[usize]) -> &'p Placed<'a> {
    path.iter().fold(p, |p, i| &p.kids[*i])
}

#[allow(clippy::too_many_arguments)]
fn kb(node: &mut Node, box_wh: (f32, f32), aspect: f32, v: i32, y: f32, delay: f32, dur: f32, x_range: (f32, f32)) {
    let Kind::Media { slot, fit } = node.kind else { return };
    let (bw, bh) = box_wh;
    if bw <= 0.0 || bh <= 0.0 {
        return;
    }
    let wider = aspect * bh > bw * 1.25;
    let c = (bw / aspect).max(bh) / bh;
    let (dw, dh) = (bh * c * aspect, bh * c);
    let s = |x: f32| if v % 2 != 0 { 1.1 - 0.07 * x } else { 1.02 + 0.07 * x };
    let pan = |x: f32| 50.0 + if v % 3 == 1 { 1.0 } else { -1.0 } * (x - 0.5) * if wider { 74.0 } else { 30.0 };
    let py = |x: f32| y + (x - 0.5) * 16.0;
    let off = |x: f32| [(bw - dw) * pan(x) / 100.0, (bh - dh) * py(x) / 100.0];
    let mut pic = Node { kind: Kind::Media { slot, fit }, ..Default::default() };
    pic.layout.abs = true;
    pic.layout.left = Some(Len::px(0.0));
    pic.layout.top = Some(Len::px(0.0));
    pic.layout.width = Some(Len::px(dw));
    pic.layout.height = Some(Len::px(dh));
    let (a, b) = x_range;
    let mut pan_a = sampled("kb-pan", At::secs(delay as f64), dur as f64, 1, |u| {
        let o = off(a + (b - a) * u);
        Props { translate: tr(o[0], o[1]), ..Default::default() }
    });
    pan_a.hold_before = true;
    pic.anims.push(pan_a);
    node.kind = Kind::Box;
    node.look.clip_children = false;
    node.anims.push(sampled("kb", At::secs(delay as f64), dur as f64, 1, |u| Props { scale: Some([s(a + (b - a) * u); 2]), ..Default::default() }));
    node.children = vec![pic];
}

fn kb_all(root: &mut Node, cls: &str, aspects: &[f32], v: i32, y: f32, len: f32, x_range: (f32, f32)) {
    let laid = sizes(root);
    let found: Vec<(Vec<usize>, (f32, f32))> = paths(root, cls).into_iter().map(|pth| {
        let q = placed_at(&laid, &pth);
        (pth, (q.w, q.h))
    }).collect();
    drop(laid);
    for (pth, wh) in found {
        let n = at_mut(root, &pth);
        let aspect = match n.kind {
            Kind::Media { slot, .. } => aspects.get(slot).copied().unwrap_or(4.0 / 3.0),
            _ => continue,
        };
        kb(n, wh, aspect, v, y, 0.0, len, x_range);
    }
}

fn cam(root: &mut Node, len: f32, hits: &[f32], subs: bool) {
    let hole = !paths(root, "hole").is_empty();
    let k = if subs { super::pages::SUBS } else { 1.0 };
    let hits = hits.to_vec();
    let (below, band) = (15.36 - 9.6, 19.2 * crate::instance::CAPTION_BAND.0);
    each(root, "cam", |_, n| {
        if subs {
            let far = Len::px(-20.0 * REM);
            n.look.clip = Some(ClipShape::Inset { sides: [far, far, Len::px((19.2 - 15.36) * REM), far], round: Len::default() });
        }
        n.anims.push(over("cam", len, |t| {
            let (mut x, mut y) = (0.0, 0.0);
            for at in &hits {
                let k = p(t, *at, 0.35);
                if k > 0.0 && k < 1.0 {
                    x += (k * 40.0).sin() * 0.09 * (1.0 - k).powi(2);
                    y += (k * 33.0).cos() * 0.12 * (1.0 - k).powi(2);
                }
            }
            let s = k * if hole { 1.0 } else { 1.0 + 0.022 * io(clamp(t / len)) };
            let ty = if subs { y.min(0.0) + band - 9.6 - below * s } else { y };
            Props { translate: tr(x * REM, ty * REM), scale: Some([s; 2]), ..Default::default() }
        }));
    });
}

fn road(root: &mut Node, enter: bool, leave: bool, vw: f32) {
    const D: f32 = 0.42;
    each(root, "road", |_, n| {
        n.look.opacity = 0.0;
        let k = (-13f32).to_radians().tan();
        n.look.matrix = Some([1.0, 0.0, k, 1.0, 0.0, 0.0]);
        if enter {
            let mut a = sampled("road-in", At::default(), D as f64, 12, |u| Props { translate: tr(out2(u) * 190.0 * vw, 0.0), opacity: Some(1.0), ..Default::default() });
            a.hold_after = false;
            n.anims.push(a);
        }
        if leave {
            let mut a = sampled("road-out", At { secs: -D as f64, len: 1.0 }, D as f64, 12, |u| Props { translate: tr((in2(u) - 1.0) * 190.0 * vw, 0.0), opacity: Some(1.0), ..Default::default() });
            a.hold_before = false;
            n.anims.push(a);
        }
    });
}

fn in2(x: f32) -> f32 {
    x * x
}

fn hole(root: &mut Node) {
    each(root, "hole", |_, n| {
        let mut a = sampled("hole", At::secs(0.15), 0.55, 16, |u| {
            let x = out(u);
            let v = Len { pct: (1.0 - x) * 50.0, px: -10.0, ..Default::default() };
            Props { clip: Some(ClipShape::Inset { sides: [v, Len::px(-100.0), v, Len::px(-100.0)], round: Len::default() }), ..Default::default() }
        });
        a.hold_before = true;
        n.anims.push(a);
    });
}

fn scene(root: &mut Node, len: f32) {
    each(root, "sun", |_, n| n.anims.push(linear("sun", Props { translate: tr(0.0, 0.0), ..Default::default() }, Props { translate: tr(0.0, -26.0 * 60.0), ..Default::default() })));
    each(root, "dash", |_, g| {
        g.kind = Kind::Box;
        for i in 0..9 {
            let z0 = |t: f32| ((i as f32 - t * 1.5).rem_euclid(9.0)) * 0.9 + 0.75;
            let yy = |z: f32| 360.0 + 285.0 / z;
            let ww = |z: f32| 13.0 / z;
            let mut d = Node { kind: Kind::Polygon { points: vec![[-1.0, 0.0], [-0.5, -1.0], [0.5, -1.0], [1.0, 0.0]] }, ..Default::default() };
            d.look.origin = [Len::px(0.0), Len::px(0.0)];
            d.look.paint = Some(crate::model::Paint::Solid { color: Color::WHITE });
            let n = ((len * RATE).ceil() as usize).max(2);
            let mut keys: Vec<Key> = Vec::new();
            let mut last_z = f32::MAX;
            for s in 0..=n {
                let t = s as f32 / n as f32 * len;
                let z = z0(t);
                let props = |z: f32| {
                    let (y0, y1) = (yy(z), yy(z + 0.42));
                    Props { translate: tr(500.0, y0), scale: Some([ww(z), y0 - y1]), ..Default::default() }
                };
                if z > last_z {
                    keys.push(Key { at: t / len, props: props(0.75) });
                }
                keys.push(Key { at: t / len, props: props(z) });
                last_z = z;
            }
            d.anims.push(Anim { keys, ..over("dash", len, |_| Props::default()) });
            g.children.push(d);
        }
    });
}

fn shapes(root: &mut Node) {
    let v = [[-0.5, 0.3], [0.4, -0.5], [0.0, -0.3], [0.7, -0.2]];
    each(root, "sh", |i, n| {
        let d = v[i.min(3)];
        n.anims.push(linear("shapes", Props { translate: tr(0.0, 0.0), ..Default::default() }, Props { translate: tr(d[0] * 10.8 * 60.0, d[1] * 10.8 * 60.0), ..Default::default() }));
    });
    each(root, "bag", |_, n| n.anims.push(sampled("bag", At::default(), 0.75, 20, |u| Props { translate: tr(0.0, -420.0 * (1.0 - back(p(u * 0.75, 0.15, 0.6)))), ..Default::default() })));
}

fn drift(root: &mut Node) {
    each(root, "tk", |i, n| {
        let (dx, dy, r) = if i > 0 { (14.0, -6.0, 1.2) } else { (-10.0, 8.0, -1.0) };
        n.anims.push(linear("drift", Props { translate: tr(0.0, 0.0), rotate: Some(0.0), ..Default::default() }, Props { translate: tr(dx * 60.0, dy * 60.0), rotate: Some(r * 60.0), ..Default::default() }));
    });
}

fn spin(root: &mut Node, from: f32) {
    each(root, "rays", |_, n| n.anims.push(linear("rays", Props { rotate: Some(from), ..Default::default() }, Props { rotate: Some(from + 2.2 * 60.0), ..Default::default() })));
}

fn odo(root: &mut Node, at: f32, dur: f32) {
    let Some(pth) = paths(root, "price").into_iter().next() else { return };
    let (text, style) = {
        let n = at_mut(root, &pth);
        let Kind::Text { text, .. } = &n.kind else { return };
        (text.clone(), n.text.clone().unwrap_or_default())
    };
    let size = style.size.px;
    {
        let n = at_mut(root, &pth);
        let mut a = sampled("odo-hide", At::secs(at as f64), dur as f64, 1, |_| Props { opacity: Some(0.0), ..Default::default() });
        a.hold_before = false;
        a.hold_after = false;
        n.anims.push(a);
    }
    let digits = text.chars().filter(|c| c.is_ascii_digit()).count();
    let mut row = Node { class: "odo".into(), ..Default::default() };
    row.layout.abs = true;
    for k in [&mut row.layout.left, &mut row.layout.top, &mut row.layout.right, &mut row.layout.bottom] {
        *k = Some(Len::px(0.0));
    }
    row.layout.flow = crate::model::Flow::Row;
    row.layout.align = Some(crate::model::Align::Center);
    row.layout.justify = Some(crate::model::Justify::Center);
    let mut show = sampled("odo-show", At::secs(at as f64), dur as f64, 1, |_| Props { opacity: Some(1.0), ..Default::default() });
    show.hold_before = false;
    show.hold_after = false;
    row.look.opacity = 0.0;
    row.anims.push(show);
    let plain = |s: &str| {
        let mut t = Node { kind: Kind::Text { text: s.into(), field: None }, text: Some(TextStyle { fit_lines: None, fit_box: None, max_w: None, ..style.clone() }), ..Default::default() };
        t.layout.hug = true;
        t.text.as_mut().unwrap().line_height = 1.0;
        t
    };
    let mut k = 0;
    for ch in text.chars() {
        if !ch.is_ascii_digit() {
            row.children.push(plain(&ch.to_string()));
            continue;
        }
        k += 1;
        let total = ch.to_digit(10).unwrap() as usize + 10 * (k - digits as i32 + 2).max(1) as usize;
        let frac = k as f32 / digits as f32;
        let d = dur * (0.6 + 0.4 * frac);
        let mut col = Node::default();
        col.layout.hug = true;
        let stack: Vec<Node> = (0..=total).map(|i| plain(&(i % 10).to_string())).collect();
        let mut inner = Node { children: stack, ..Default::default() };
        let mut keys = vec![Key { at: 0.0, props: Props { translate: tr(0.0, 0.0), ..Default::default() } }];
        let mut prev = 0usize;
        let steps = (d * RATE * 2.0).ceil() as usize;
        for s in 1..=steps {
            let u = s as f32 / steps as f32;
            let j = (total as f32 * out2(u)).round() as usize;
            if j != prev {
                keys.push(Key { at: u, props: Props { translate: tr(0.0, -(prev as f32) * size), ..Default::default() } });
                keys.push(Key { at: u, props: Props { translate: tr(0.0, -(j as f32) * size), ..Default::default() } });
                prev = j;
            }
        }
        let mut a = over("odo", d, |_| Props::default());
        a.delay = At::secs(at as f64);
        a.keys = keys;
        inner.anims.push(a);
        col.layout.height = Some(Len::px(size));
        col.look.clip_children = true;
        col.children.push(inner);
        row.children.push(col);
    }
    let parent = &pth[..pth.len() - 1];
    at_mut(root, parent).children.push(row);
}

pub fn mix(a: [u8; 4], b: [u8; 4], k: f32) -> Color {
    let m = |i: usize| (a[i] as f32 * k + b[i] as f32 * (1.0 - k)).round() as u8;
    Color::Rgba([m(0), m(1), m(2), m(3)])
}

pub fn apply(root: &mut Node, kind: &str, v: &V, len: f32, aspects: &[f32], stage: (f32, f32), th: &dyn Fn(&str) -> [u8; 4]) {
    root.layout.width = Some(Len::px(stage.0));
    root.layout.height = Some(Len::px(stage.1));
    road(root, v.enter == "road", v.leave == "road", stage.0 / 100.0);
    hole(root);
    scene(root, len);
    shapes(root);
    let a = if v.was.is_empty() { 0.0 } else { 0.25 };
    let hits: &[f32] = match kind {
        "carPrice" => &[0.34],
        "promoOpen" => &[0.28],
        "promoPrice" => &[a + 0.22],
        _ => &[],
    };
    cam(root, len, hits, v.subs);
    let x = (0.0, 1.0);
    match kind {
        "carOpen" => {
            each(root, "photo", |_, n| {
                if !has(n, "hole") {
                    n.anims.push(sampled("rise", At::default(), 0.7, 21, |u| {
                        let x = out(u);
                        Props { translate: tr(0.0, (1.0 - x) * 8.0 * REM), scale: Some([0.82 + 0.18 * x, (0.82 + 0.18 * x) * ((1.0 - x) * 42.0).to_radians().cos()]), ..Default::default() }
                    }));
                }
            });
            kb_all(root, "ph", aspects, v.vv, 50.0, len, x);
            if v.leave == "morph" {
                let [l0, t0, w0, h0] = super::pages::frame("open", v.wide);
                let [l1, t1, w1, h1] = super::pages::frame("shot", v.wide);
                each(root, "photo", |_, n| {
                    let mut a = sampled("morph", At { secs: -0.5, len: 1.0 }, 0.5, 15, |u| {
                        let m = io(u);
                        let mix = |a: f32, b: f32| a + (b - a) * m;
                        let (w, h) = (mix(w0, w1), mix(h0, h1));
                        let (cx, cy) = (mix(l0, l1) + w / 2.0 - (l0 + w0 / 2.0), mix(t0, t1) + h / 2.0 - (t0 + h0 / 2.0));
                        Props { translate: tr(cx * REM, cy * REM), scale: Some([w / w0, h / h0]), ..Default::default() }
                    });
                    a.hold_before = false;
                    n.anims.push(a);
                });
            }
        }
        "carShot" => {
            kb_all(root, "ph", aspects, v.vv, 50.0, len, x);
            kb_all(root, "phprev", aspects, v.pv, 50.0, len, (1.0, 1.0));
            let has_prev = !paths(root, "prev").is_empty();
            if has_prev {
                let vv = v.vv.rem_euclid(3);
                let cur = move |u: f32| {
                    let x = out(u);
                    match vv {
                        0 => Props { translate: tr((1.0 - x) * 12.0 * REM, 0.0), rotate: Some((1.0 - x) * 9.0), ..Default::default() },
                        1 => Props { translate: tr(0.0, (x - 1.0) * 13.0 * REM), rotate: Some((x - 1.0) * 6.0), ..Default::default() },
                        _ => Props { clip: Some(ClipShape::Inset { sides: [Len::px(0.0), Len::px(0.0), Len::px(0.0), Len::pct((1.0 - x) * 100.0)], round: Len::px(34.0) }), ..Default::default() },
                    }
                };
                let prev = move |u: f32| {
                    let x = out(u);
                    let mut pr = match vv {
                        0 => Props { translate: tr(-x * 0.8 * REM, 0.0), scale: Some([1.0 - 0.12 * x; 2]), rotate: Some(-x * 3.0), ..Default::default() },
                        1 => Props { translate: tr(0.0, x * 0.5 * REM), scale: Some([1.0 - 0.12 * x; 2]), ..Default::default() },
                        _ => Props { translate: tr(-x * 3.0 * REM, 0.0), ..Default::default() },
                    };
                    pr.brightness = Some(1.0 - 0.3 * x);
                    pr.opacity = Some(if u < 1.0 { 1.0 } else { 0.0 });
                    pr
                };
                each(root, "photo", |_, n| {
                    if has(n, "cur") {
                        n.anims.push(sampled("cur", At::default(), 0.6, 18, cur));
                    } else if has(n, "prev") {
                        n.anims.push(sampled("prev", At::default(), 0.6, 18, prev));
                    }
                });
            }
            each(root, "was", |_, n| n.anims.push(sampled("was", At::default(), 0.6, 18, |u| Props { opacity: Some(if u < 1.0 { 0.5 * (1.0 - out(u)) } else { 0.0 }), ..Default::default() })));
            if !paths(root, "was").is_empty() {
                each(root, "now", |_, n| n.anims.push(sampled("now", At::default(), 0.6, 18, |u| Props { opacity: Some(0.5 * out(u)), ..Default::default() })));
            }
            each(root, "cur", |_, n| {
                if has(n, "ln") {
                    let mut f = Node::default();
                    f.layout.abs = true;
                    for k in [&mut f.layout.left, &mut f.layout.top, &mut f.layout.right, &mut f.layout.bottom] {
                        *k = Some(Len::px(0.0));
                    }
                    f.look.fill = vec![crate::model::Fill { paint: crate::model::Paint::Solid { color: Color::Rgba(th("acc")) }, pos: Default::default(), size: None, tile: false }];
                    f.look.origin = [Len::px(0.0), Len::pct(50.0)];
                    f.anims.push(over("lane", len, |t| Props { scale: Some([clamp(t / len), 1.0]), ..Default::default() }));
                    n.children.push(f);
                }
            });
        }
        "carList" => {
            kb_all(root, "ph", aspects, v.vv, 68.0, len, x);
            let rows = paths(root, "row");
            let k = rows.len().max(1) as f32;
            let step = (0.95f32).min((len - 1.2) / k);
            let last = rows.len().saturating_sub(1);
            for (i, pth) in rows.iter().enumerate() {
                let at = 0.2 + i as f32 * step;
                let is_last = i == last;
                let n = at_mut(root, pth);
                n.anims.push(over("row", len, move |t| {
                    let x = out(p(t, at, 0.45));
                    Props { translate: tr((x - 1.0) * 4.0 * REM, 0.0), opacity: Some(if t >= at { clamp(x * 2.0) } else { 0.0 }), ..Default::default() }
                }));
                let kk = move |t: f32| if t < at { 1.0 } else { 1.0 - if is_last { 0.0 } else { p(t, at + step, 0.3) } };
                let (acc, card, on, ci) = (th("acc"), th("card"), th("on"), th("ci"));
                n.anims.push(over("row-color", len, move |t| Props { fill_color: Some(mix(acc, card, kk(t))), ..Default::default() }));
                each(n, &format!("x{}", i + 1), |_, c| c.anims.push(over("row-ink", len, move |t| Props { color: Some(mix(on, ci, kk(t))), ..Default::default() })));
                each(n, "tickp", |_, c| c.anims.push(over("tick", len, move |t| Props { draw: Some(p(t, at + 0.2, 0.3)), ..Default::default() })));
            }
        }
        "carPrice" => {
            odo(root, 0.12, 0.75);
            kb_all(root, "ph", aspects, 0, 74.0, len, x);
        }
        "end" => {
            if let Some(pth) = paths(root, "col").into_iter().next() {
                let k = {
                    let laid = sizes(root);
                    let q = placed_at(&laid, &pth);
                    let tall = match (q.kids.first(), q.kids.last()) {
                        (Some(a), Some(b)) => b.y + b.h - a.y,
                        _ => 0.0,
                    };
                    if tall > q.h + 0.5 { q.h / tall } else { 1.0 }
                };
                at_mut(root, &pth).look.scale = [k, k];
            }
            kb_all(root, "ph", aspects, 0, 50.0, len, x);
            let tap = (1.5f32).max(len * 0.5);
            let press = move |t: f32| {
                let k = t - tap;
                if k > 0.0 && k < 0.3 { (k / 0.3 * std::f32::consts::PI).sin() } else { 0.0 }
            };
            each(root, "av", |_, n| n.anims.push(over("av", len, move |t| Props { scale: Some([(0.7 + 0.3 * back(p(t, 0.0, 0.45))) * (1.0 - 0.06 * press(t)); 2]), ..Default::default() })));
            each(root, "go", |_, n| {
                let mut a = sampled("press", At::secs(tap as f64), 0.3, 12, |u| Props { scale: Some([1.0 - 0.07 * (u * std::f32::consts::PI).sin(); 2]), ..Default::default() });
                a.hold_before = false;
                a.hold_after = false;
                n.anims.push(a);
            });
            each(root, "dot", |_, n| {
                n.anims.push(over("dot", len, move |t| {
                    let k = t - tap;
                    let bump = if k > 0.38 && k < 0.75 { ((k - 0.38) / 0.37 * std::f32::consts::PI).sin() } else { 0.0 };
                    Props { scale: Some([1.0 + 0.28 * bump - 0.12 * press(t); 2]), ..Default::default() }
                }))
            });
            each(root, "plus", |_, n| {
                n.look.origin = [Len::px(24.0), Len::px(24.0)];
                n.anims.push(over("plus", len, move |t| {
                    let k = t - tap;
                    let s = 1.0 - out(p(k, 0.2, 0.16));
                    Props { rotate: Some(out(p(k, 0.0, 0.22)) * 135.0), scale: Some([s; 2]), opacity: Some(if k < 0.36 { 1.0 } else { 0.0 }), ..Default::default() }
                }))
            });
            each(root, "tick", |_, n| n.anims.push(over("tick", len, move |t| {
                let k = t - tap;
                Props { draw: Some(out(p(k, 0.4, 0.3))), opacity: Some(if k > 0.4 { 1.0 } else { 0.0 }), ..Default::default() }
            })));
            each(root, "ring", |_, n| n.anims.push(over("ring", len, move |t| {
                let r = p(t - tap, 0.38, 0.7);
                Props { scale: Some([1.0 + 0.6 * r; 2]), opacity: Some(if r > 0.0 && r < 1.0 { 1.0 - r } else { 0.0 }), ..Default::default() }
            })));
        }
        "promoOpen" => {
            drift(root);
            spin(root, 0.0);
            kb_all(root, "ph", aspects, 0, 60.0, len, x);
        }
        "promoOffer" => {
            spin(root, 8.0);
            each(root, "out", |_, n| n.anims.push(sampled("reveal", At::default(), 0.7, 21, |u| {
                let x = 0.28 + 0.72 * io(u);
                Props { clip: Some(ClipShape::Inset { sides: [Len::px(0.0), Len::px(0.0), Len::pct((1.0 - x) * 100.0), Len::px(0.0)], round: Len::default() }), ..Default::default() }
            })));
            let stills = paths(root, "still");
            let each_len = len / stills.len().max(1) as f32;
            let laid_sizes: Vec<(f32, f32)> = {
                let laid = sizes(root);
                stills.iter().map(|pth| { let q = placed_at(&laid, pth); (q.w, q.h) }).collect()
            };
            for (i, pth) in stills.iter().enumerate() {
                let n = at_mut(root, pth);
                n.anims.push(over("still", len, move |t| {
                    let pp = if i > 0 { io(p(t, i as f32 * each_len - 0.25, 0.5)) } else { 1.0 };
                    let vis = pp > 0.0 && t < (i as f32 + 1.0) * each_len + 0.3;
                    let clip = if pp < 1.0 {
                        let k = Len::pct((1.0 - pp) * 100.0);
                        Some(if i % 2 == 1 { ClipShape::Inset { sides: [Len::px(0.0), Len::px(0.0), Len::px(0.0), k], round: Len::default() } } else { ClipShape::Inset { sides: [k, Len::px(0.0), Len::px(0.0), Len::px(0.0)], round: Len::default() } })
                    } else {
                        Some(ClipShape::Inset { sides: Default::default(), round: Len::default() })
                    };
                    Props { opacity: Some(if vis { 1.0 } else { 0.0 }), clip, ..Default::default() }
                }));
                let (bw, bh) = laid_sizes[i];
                if let Some(c) = n.children.first_mut() {
                    let aspect = match c.kind { Kind::Media { slot, .. } => aspects.get(slot).copied().unwrap_or(4.0 / 3.0), _ => 4.0 / 3.0 };
                    let d0 = i as f32 * each_len;
                    kb(c, (bw, bh), aspect, i as i32, 66.0, d0.max(0.0), each_len, (0.0, 1.0));
                }
            }
            kb_all(root, "ph", aspects, 0, 66.0, len, x);
            let rows = paths(root, "row");
            let step = (0.55f32).min((len - 2.0) / rows.len().max(1) as f32);
            for (i, pth) in rows.iter().enumerate() {
                let at = 0.4 + i as f32 * step;
                let n = at_mut(root, pth);
                n.look.origin = [Len::px(0.0), Len::pct(50.0)];
                n.anims.push(over("row", len, move |t| {
                    let pp = p(t, at, 0.4);
                    Props { scale: Some([0.7 + 0.3 * back(pp); 2]), opacity: Some(if pp > 0.0 { 1.0 } else { 0.0 }), ..Default::default() }
                }));
                each(n, "tickp", |_, c| c.anims.push(over("tick", len, move |t| Props { draw: Some(p(t, at + 0.15, 0.3)), ..Default::default() })));
            }
        }
        "promoPrice" => {
            let a = if v.was.is_empty() { 0.0 } else { 0.25 };
            drift(root);
            kb_all(root, "ph", aspects, 1, 60.0, len, x);
            spin(root, 16.0);
            odo(root, a, 0.75);
            each(root, "wv", |_, n| {
                for c in n.children.iter_mut().filter(|c| matches!(c.kind, Kind::Box)) {
                    c.anims.push(sampled("strike", At::secs(0.15), 0.3, 12, |u| Props { scale: Some([io(u), 1.0]), ..Default::default() }));
                }
            });
        }
        "promoEnd" => {
            spin(root, 24.0);
            drift(root);
            let k0 = (1.6f32).max(len * 0.55);
            each(root, "btn", |_, n| {
                let mut a = sampled("press", At::secs(k0 as f64), 0.32, 12, |u| Props { scale: Some([1.0 - 0.07 * (u * std::f32::consts::PI).sin(); 2]), ..Default::default() });
                a.hold_before = false;
                a.hold_after = false;
                n.anims.push(a);
            });
            each(root, "rip", |_, n| n.anims.push(over("ripple", len, move |t| {
                let r = out2(p(t - k0, 0.14, 0.75));
                Props { scale: Some([1.0 + 0.14 * r, 1.0 + 0.6 * r]), opacity: Some(if r > 0.0 && r < 1.0 { 1.0 - r } else { 0.0 }), ..Default::default() }
            })));
        }
        "talkName" => each(root, "bar", |_, n| n.anims.push(over("bar", len, move |t| Props { scale: Some([1.0, out(p(t, 0.0, 0.35)) * (1.0 - ein(p(t, len - 0.25, 0.22)))]), ..Default::default() }))),
        "talkKey" => each(root, "un", |_, n| n.anims.push(sampled("underline", At::secs(0.22), 0.4, 12, |u| Props { scale: Some([io(u), 1.0]), ..Default::default() }))),
        "talkBar" => {
            each(root, "bars", |_, n| n.anims.push(sampled("bars", At::default(), 0.3, 4, |u| Props { opacity: Some(u), ..Default::default() })));
            let segs = v.segs.clone();
            for (i, s) in segs.iter().enumerate() {
                let [a, b] = *s;
                each(root, &format!("s{i}"), |_, n| {
                    if !has(n, "seg") {
                        return;
                    }
                    let mut f = Node::default();
                    f.layout.abs = true;
                    for k in [&mut f.layout.left, &mut f.layout.top, &mut f.layout.right, &mut f.layout.bottom] {
                        *k = Some(Len::px(0.0));
                    }
                    f.look.fill = vec![crate::model::Fill { paint: crate::model::Paint::Solid { color: Color::Rgba(th("acc")) }, pos: Default::default(), size: None, tile: false }];
                    f.look.origin = [Len::px(0.0), Len::pct(50.0)];
                    let mut an = sampled("seg", At::secs(a as f64), (b - a).max(0.01) as f64, 2, |u| Props { scale: Some([u, 1.0]), ..Default::default() });
                    an.hold_before = true;
                    f.anims.push(an);
                    n.children.push(f);
                });
                each(root, &format!("c{i}"), |_, n| {
                    if !has(n, "ch") {
                        return;
                    }
                    n.anims.push(over("chapter", len, move |t| {
                        let x = out(p(t, a, 0.4));
                        Props { opacity: Some(if t >= a && t < b { 1.0 } else { 0.0 }), clip: Some(ClipShape::Inset { sides: [Len::px(0.0), Len::pct((1.0 - x) * 100.0), Len::px(0.0), Len::px(0.0)], round: Len::default() }), ..Default::default() }
                    }));
                });
            }
        }
        _ => {}
    }
}
