
use yunxin_render_fx::anims::{self, Slot, ANIMS};
use yunxin_render_fx::catalog;
use yunxin_render_fx::ease::{self, Ease};
use yunxin_render_fx::effects::{self, EffectParams, EFFECTS};
use yunxin_render_fx::filters::{self, Cube, Grade, CUBE_SIZE, FILTERS, LOOKS};
use yunxin_render_fx::layer::{Clip, LayerState, Motion, P};
use yunxin_render_fx::transitions::{self, Kind, TRANSITIONS};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() >> 11) as f32 / (1u64 << 53) as f32 * (hi - lo)
    }
}

fn fields(s: &LayerState) -> [(&'static str, f32); 10] {
    [("tx", s.tx), ("ty", s.ty), ("scale", s.scale), ("rotate", s.rotate), ("rotate_y", s.rotate_y), ("opacity", s.opacity), ("blur", s.blur), ("brightness", s.brightness), ("saturate", s.saturate), ("clip_k", s.clip_k)]
}

fn check_sane(s: &LayerState, what: &str) {
    for (n, v) in fields(s) {
        assert!(v.is_finite(), "{what}：{n} 不是有限数 {v}");
    }
    assert!((0.0..=1.0).contains(&s.opacity), "{what}：不透明度 {} 超出 0–1", s.opacity);
    assert!(s.scale > 0.0, "{what}：缩放 {} 不是正数", s.scale);
    assert!(s.blur >= 0.0, "{what}：模糊 {} 是负的", s.blur);
    assert!(s.brightness >= 0.0 && s.saturate >= 0.0, "{what}：亮度 {} 或饱和度 {} 是负的", s.brightness, s.saturate);
    assert!(s.clip_k >= 0.0, "{what}：裁形大小 {} 是负的", s.clip_k);
}

fn motions_of(k: &Kind) -> Vec<Motion> {
    match k {
        Kind::Lap { a, b } | Kind::Turn { a, b } => vec![*a, *b],
        _ => vec![],
    }
}

const NAMED: [(&str, Ease); 8] = [("EASE", ease::EASE), ("EASE_IN", ease::EASE_IN), ("EASE_OUT", ease::EASE_OUT), ("EASE_IN_OUT", ease::EASE_IN_OUT), ("SWIFT", ease::SWIFT), ("OUT", ease::OUT), ("IN", ease::IN), ("Linear", Ease::Linear)];

#[test]
fn ease_curves_stay_in_unit_range_and_are_pinned() {
    let mut cases = 0;
    let check = |e: Ease, name: &str, monotone: bool| {
        let mut prev = -1.0f32;
        assert!(e.at(0.0).abs() < 1e-3 && (e.at(1.0) - 1.0).abs() < 1e-3, "{name}：两头没钉死 {} {}", e.at(0.0), e.at(1.0));
        for i in 0..=1000 {
            let x = i as f32 / 1000.0;
            let y = e.at(x);
            assert!((-1e-5..=1.0 + 1e-5).contains(&y), "{name}：at({x}) = {y} 超出 0–1");
            if monotone {
                assert!(y >= prev - 1e-5, "{name}：在 {x} 处往回走了 {prev} → {y}");
                prev = y;
            }
        }
        for x in [-5.0, -0.001, 1.001, 7.0, f32::INFINITY, f32::NEG_INFINITY] {
            let want = e.at(x.clamp(0.0, 1.0));
            assert_eq!(e.at(x), want, "{name}：进度 {x} 没夹到 0–1");
        }
    };
    for (n, e) in NAMED {
        assert!(e.at(0.0).abs() < 1e-5 && (e.at(1.0) - 1.0).abs() < 1e-5, "{n}：具名曲线两头没钉死");
        check(e, n, true);
        cases += 1;
    }
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let (x1, x2, y1, y2) = (r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0));
        check(Ease::Bezier(x1, y1, x2, y2), &format!("seed {seed} Bezier({x1},{y1},{x2},{y2})"), y1 <= y2);
        cases += 1;
    }
    assert!(cases > 1500);
}

#[test]
fn cubic_in_out_is_monotone_and_symmetric() {
    let mut prev = 0.0;
    assert_eq!(ease::cubic_in_out(0.0), 0.0);
    assert!((ease::cubic_in_out(1.0) - 1.0).abs() < 1e-6);
    for i in 0..=10000 {
        let u = i as f32 / 10000.0;
        let y = ease::cubic_in_out(u);
        assert!(y >= prev - 1e-6 && (0.0..=1.0 + 1e-6).contains(&y), "u={u} y={y} prev={prev}");
        assert!((y + ease::cubic_in_out(1.0 - u) - 1.0).abs() < 1e-5, "u={u} 不是中心对称");
        prev = y;
    }
}

#[test]
fn keyframe_tables_are_ordered_and_unique() {
    let mut all: Vec<(String, Motion)> = ANIMS.iter().map(|a| (a.id.to_string(), a.motion)).collect();
    for t in TRANSITIONS {
        for (i, m) in motions_of(&t.kind).into_iter().enumerate() {
            all.push((format!("{}#{i}", t.id), m));
        }
    }
    for (name, m) in &all {
        let mut prev = -1.0f32;
        for (at, props) in m.kf {
            assert!((0.0..=1.0).contains(at), "{name}：关键帧时刻 {at} 不在 0–1");
            assert!(*at >= prev, "{name}：关键帧乱序 {prev} → {at}");
            prev = *at;
            for (i, (p, v)) in props.iter().enumerate() {
                assert!(v.is_finite(), "{name}：{p:?} 的值不是有限数");
                assert!(props[..i].iter().all(|(q, _)| q != p), "{name}：{at} 处 {p:?} 写了两遍");
            }
        }
        let uses_clip_k = m.kf.iter().any(|(_, ps)| ps.iter().any(|(p, _)| *p == P::ClipK));
        assert_eq!(uses_clip_k, m.clip != Clip::None, "{name}：ClipK 关键帧和 clip 种类对不上");
    }
}

#[test]
fn every_animation_and_transition_state_is_sane() {
    let mut n = 0;
    for a in ANIMS {
        for i in -50..=2050 {
            let u = i as f32 / 2000.0;
            let s = a.motion.at(u);
            check_sane(&s, &format!("动画 {} u={u}", a.id));
            assert!(s.visible, "{}：动画把层藏起来了", a.id);
            if a.motion.clip == Clip::None {
                assert_eq!(s.clip_k, 1.0, "{}：没有裁形时 clip_k 应该是 1", a.id);
            }
            n += 1;
        }
    }
    for t in TRANSITIONS {
        for i in -50..=2050 {
            let p = i as f32 / 2000.0;
            let f = transitions::frame(t, p);
            check_sane(&f.a, &format!("转场 {} p={p} 前一层", t.id));
            check_sane(&f.b, &format!("转场 {} p={p} 后一层", t.id));
            assert!(f.dip.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)), "转场 {} p={p}：纯色层 {:?} 超出 0–1", t.id, f.dip);
            n += 1;
        }
        let pp = transitions::poster_progress(t);
        assert!((0.0..=1.0).contains(&pp), "转场 {} 的缩略图进度 {pp} 不在 0–1", t.id);
        assert!(t.ms >= 100 && t.ms <= 5000, "转场 {} 默认时长 {} 毫秒不合理", t.id, t.ms);
    }
    assert!(n > 100_000);
}

#[test]
fn animation_ends_are_the_resting_state_in_every_field() {
    for a in ANIMS {
        let (s0, s1) = (a.motion.at(0.0), a.motion.at(1.0));
        let rest = |s: &LayerState, what: &str| {
            let ok = s.tx.abs() < 1e-4 && s.ty.abs() < 1e-4 && (s.scale - 1.0).abs() < 1e-4 && s.rotate.abs() < 1e-3 && s.rotate_y.abs() < 1e-3 && (s.opacity - 1.0).abs() < 1e-4 && s.blur.abs() < 1e-3 && (s.brightness - 1.0).abs() < 1e-4 && (s.saturate - 1.0).abs() < 1e-4;
            assert!(ok, "动画 {} {what}不是原样：{s:?}", a.id);
        };
        match a.slot {
            Slot::In => {
                rest(&s1, "播完时");
                assert!(s0 != s1, "{}：入场开头和结尾一样", a.id);
            }
            Slot::Out => {
                rest(&s0, "开头");
                assert!(s0 != s1, "{}：出场开头和结尾一样", a.id);
            }
            Slot::Loop => {
                let wrap = (s0.rotate - s1.rotate).rem_euclid(360.0);
                let wrap = wrap.min(360.0 - wrap);
                assert!(wrap < 1e-3, "{}：循环首尾旋转 {} {} 接不上", a.id, s0.rotate, s1.rotate);
                let (a0, a1) = (fields(&s0), fields(&s1));
                for ((n, x), (_, y)) in a0.iter().zip(a1.iter()) {
                    if *n != "rotate" {
                        assert!((x - y).abs() < 1e-4, "{}：循环首尾 {n} 接不上 {x} → {y}", a.id);
                    }
                }
            }
        }
    }
}

#[test]
fn out_animation_ends_invisible_and_in_animation_starts_invisible() {
    let hidden = |s: &LayerState| s.opacity < 1e-4 || s.clip_k < 1e-4 || s.tx.abs() >= 1.0 || s.ty.abs() >= 1.0 || s.scale < 0.02;
    for a in ANIMS.iter().filter(|a| a.slot != Slot::Loop && !a.sticker) {
        let s = if a.slot == Slot::In { a.motion.at(0.0) } else { a.motion.at(1.0) };
        assert!(hidden(&s), "动画 {}（{:?}）起点/终点还看得见：{s:?}", a.id, a.slot);
    }
}

#[test]
fn layer_state_then_is_a_commutative_monoid_on_numbers() {
    let rnd = |r: &mut Rng| LayerState {
        tx: r.f(-2.0, 2.0),
        ty: r.f(-2.0, 2.0),
        scale: r.f(0.05, 3.0),
        rotate: r.f(-720.0, 720.0),
        rotate_y: r.f(-90.0, 90.0),
        opacity: r.f(0.0, 1.0),
        blur: r.f(0.0, 60.0),
        brightness: r.f(0.0, 4.0),
        saturate: r.f(0.0, 3.0),
        clip: Clip::None,
        clip_k: 1.0,
        visible: r.range(0, 4) != 0,
    };
    let rnd = |r: &mut Rng| {
        let mut s = rnd(r);
        if r.range(0, 1) == 0 {
            s.clip = [Clip::Circle, Clip::Doors, Clip::Wipe][r.range(0, 2) as usize];
            s.clip_k = r.f(0.0, 2.6);
        }
        s
    };
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let (a, b, c) = (rnd(&mut r), rnd(&mut r), rnd(&mut r));
        assert_eq!(a.then(LayerState::default()), a, "seed {seed}：右单位元");
        assert_eq!(LayerState::default().then(a), a, "seed {seed}：左单位元");
        let (ab, ba) = (a.then(b), b.then(a));
        let near = |x: f32, y: f32| (x - y).abs() <= 1e-3 * (1.0 + x.abs().max(y.abs()));
        for ((n, x), (_, y)) in fields(&ab).iter().zip(fields(&ba).iter()) {
            if *n != "clip_k" {
                assert!(near(*x, *y), "seed {seed}：交换后 {n} 不同 {x} vs {y}");
            }
        }
        assert_eq!(ab.visible, ba.visible, "seed {seed}");
        let (l, rr) = (a.then(b).then(c), a.then(b.then(c)));
        for ((n, x), (_, y)) in fields(&l).iter().zip(fields(&rr).iter()) {
            if *n != "clip_k" {
                assert!(near(*x, *y), "seed {seed}：结合律 {n} 不同 {x} vs {y}");
            }
        }
        assert_eq!(l.clip, rr.clip, "seed {seed}：结合律 clip");
        assert_eq!(l.clip_k, rr.clip_k, "seed {seed}：结合律 clip_k");
        assert!(ab.opacity <= a.opacity.min(b.opacity) + 1e-6, "seed {seed}：叠加后更不透明了");
        assert_eq!(ab.visible, a.visible && b.visible);
        if b.clip != Clip::None {
            assert_eq!((ab.clip, ab.clip_k), (b.clip, b.clip_k));
        } else {
            assert_eq!((ab.clip, ab.clip_k), (a.clip, a.clip_k));
        }
    }
    assert!(LayerState::default().is_identity() && !LayerState::hidden().is_identity());
    for seed in 1..=500u64 {
        let mut r = Rng::new(seed);
        let s = rnd(&mut r);
        assert_eq!(s.is_identity(), s == LayerState::default());
    }
}

#[test]
fn combined_animations_ignore_unknown_names_and_order() {
    for seed in 1..=2000u64 {
        let mut r = Rng::new(seed);
        let (a, b) = (&ANIMS[r.range(0, ANIMS.len() as i64 - 1) as usize], &ANIMS[r.range(0, ANIMS.len() as i64 - 1) as usize]);
        let (pa, pb) = (r.f(-0.5, 1.5), r.f(-0.5, 1.5));
        let ab = anims::combined([(a.id, pa), (b.id, pb)]);
        let ba = anims::combined([(b.id, pb), (a.id, pa)]);
        let junk = anims::combined([(a.id, pa), ("没有这个动画", 0.3), (b.id, pb)]);
        assert_eq!(ab, junk, "seed {seed}：夹进去一个不认识的名字，结果变了");
        for ((n, x), (_, y)) in fields(&ab).iter().zip(fields(&ba).iter()) {
            if *n != "clip_k" {
                assert!((x - y).abs() <= 1e-3 * (1.0 + x.abs()), "seed {seed}：{} 和 {} 换顺序后 {n} 不同 {x} vs {y}", a.id, b.id);
            }
        }
        assert_eq!(anims::state(a.id, pa), anims::state(a.id, pa.clamp(0.0, 1.0)), "seed {seed}：{} 进度 {pa} 没夹", a.id);
    }
    assert_eq!(anims::combined(std::iter::empty::<(&str, f32)>()), LayerState::default());
}

#[test]
fn transition_frames_clamp_progress_and_follow_their_kind() {
    for t in TRANSITIONS {
        assert_eq!(transitions::frame(t, -0.3), transitions::frame(t, 0.0), "{}：p<0 没夹", t.id);
        assert_eq!(transitions::frame(t, 1.7), transitions::frame(t, 1.0), "{}：p>1 没夹", t.id);
        assert_eq!(transitions::frame(t, f32::INFINITY), transitions::frame(t, 1.0), "{}：p=inf", t.id);
        for i in 0..=2000 {
            let p = i as f32 / 2000.0;
            let f = transitions::frame(t, p);
            assert!(f.a.visible || f.b.visible, "{} p={p}：两层都看不见", t.id);
            match t.kind {
                Kind::Dissolve => {
                    assert_eq!(f.a, LayerState::default(), "{} p={p}", t.id);
                    assert_eq!(f.b.opacity, p, "{} p={p}：叠化后一层不透明度不是 p", t.id);
                    assert_eq!(f.sub, 0);
                }
                Kind::Dip(white) => {
                    assert_eq!(f.sub, 1);
                    let c = if white { 1.0 } else { 0.0 };
                    assert_eq!(&f.dip[..3], &[c, c, c], "{} p={p}", t.id);
                    if i == 0 || i == 2000 {
                        assert!(f.dip[3].abs() < 1e-6, "{} 头尾要全透明，实际 {}", t.id, f.dip[3]);
                    }
                    if i == 1000 {
                        assert!((f.dip[3] - 1.0).abs() < 1e-5, "{} 正中间要盖满，实际 {}", t.id, f.dip[3]);
                    }
                    assert_eq!(f.a.visible, p < 0.5, "{} p={p}", t.id);
                    assert_eq!(f.b.visible, p >= 0.5, "{} p={p}", t.id);
                }
                Kind::Page(s) | Kind::Special(s) => {
                    assert_eq!(f.sub, s);
                    assert_eq!((f.a.visible, f.b.visible), (p < 0.5, p >= 0.5), "{} p={p}：硬切接缝不在正中间", t.id);
                }
                Kind::Turn { .. } => {
                    assert_eq!((f.a.visible, f.b.visible), (p < 0.5, p >= 0.5), "{} p={p}：先走后来的接缝不在正中间", t.id);
                }
                Kind::Lap { .. } => {
                    assert!(f.a.visible && f.b.visible, "{} p={p}：两个镜头一起动时某一个被藏了", t.id);
                    assert_eq!(f.sub, 0);
                }
            }
        }
    }
}

#[test]
fn transition_motion_is_continuous_in_progress() {
    let tol = |n: &str| if matches!(n, "rotate" | "rotate_y" | "blur") { 0.2 } else { 0.015 };
    let step = 1.0 / 2000.0;
    for t in TRANSITIONS {
        let (lap, turn) = match t.kind {
            Kind::Lap { .. } => (true, false),
            Kind::Turn { .. } => (false, true),
            _ => continue,
        };
        for i in 0..2000 {
            let (p, q) = (i as f32 * step, (i + 1) as f32 * step);
            if turn && p < 0.5 && q >= 0.5 {
                continue;
            }
            let (f, g) = (transitions::frame(t, p), transitions::frame(t, q));
            for (x, y, side) in [(&f.a, &g.a, "前"), (&f.b, &g.b, "后")] {
                if !x.visible || !y.visible {
                    continue;
                }
                for ((n, u), (_, v)) in fields(x).iter().zip(fields(y).iter()) {
                    let k = if turn { 2.0 } else { 1.0 };
                    assert!((u - v).abs() <= tol(n) * k, "{} {side}一层 {n} 在 p={p}→{q} 跳了 {u} → {v}", t.id);
                }
            }
        }
        assert!(lap ^ turn);
    }
}

#[test]
fn effect_params_always_land_in_range() {
    let keys = ["intensity", "speed", "seed", "其他", "Intensity", ""];
    let specials = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0, 1.0, -1.0, 0.25, 4.0, 999.0, 999.5, 1000.0, 1e12, -1e12, 0.249, 4.001];
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 8);
        let entries: Vec<(String, f64)> = (0..n)
            .map(|_| {
                let k = keys[r.range(0, keys.len() as i64 - 1) as usize].to_string();
                let v = if r.range(0, 2) == 0 { specials[r.range(0, specials.len() as i64 - 1) as usize] } else { r.f(-10.0, 1500.0) as f64 };
                (k, v)
            })
            .collect();
        let as_pairs = |e: &[(String, f64)]| EffectParams::from_map(e.iter().map(|(k, v)| (k, v)));
        let p = as_pairs(&entries);
        let why = format!("seed {seed} {entries:?} -> {p:?}");
        assert!(p.intensity.is_finite() && (0.0..=1.0).contains(&p.intensity), "{why}");
        assert!(p.speed.is_finite() && (0.25..=4.0).contains(&p.speed), "{why}");
        assert!(p.seed <= 999, "{why}");
        let again: Vec<(String, f64)> = vec![("intensity".into(), p.intensity as f64), ("speed".into(), p.speed as f64), ("seed".into(), p.seed as f64)];
        assert_eq!(as_pairs(&again), p, "{why}：把结果再读一遍变了");
        let mut rev = entries.clone();
        rev.reverse();
        let q = as_pairs(&rev);
        assert!((0.0..=1.0).contains(&q.intensity) && (0.25..=4.0).contains(&q.speed) && q.seed <= 999, "{why}");
    }
    assert_eq!(EffectParams::from_map(std::iter::empty()), EffectParams::default());
}

#[test]
fn huge_effect_params_clamp_to_the_limits_not_to_default() {
    use std::collections::BTreeMap;
    for (k, v, want) in [("speed", 1e40, 4.0f32), ("speed", -1e40, 0.25), ("seed", 1e40, 999.0), ("intensity", -1e40, 0.0)] {
        let m: BTreeMap<String, f64> = [(k.to_string(), v)].into();
        let p = EffectParams::from_map(&m);
        let got = match k {
            "speed" => p.speed,
            "seed" => p.seed as f32,
            _ => p.intensity,
        };
        assert_eq!(got, want, "{k}={v} 应该夹到 {want}，实际 {got}");
    }
}

#[test]
fn effect_params_are_monotone_in_the_input() {
    use std::collections::BTreeMap;
    for key in ["intensity", "speed", "seed"] {
        let get = |v: f64| {
            let m: BTreeMap<String, f64> = [(key.to_string(), v)].into();
            let p = EffectParams::from_map(&m);
            match key {
                "speed" => p.speed,
                "seed" => p.seed as f32,
                _ => p.intensity,
            }
        };
        let mut prev = f32::NEG_INFINITY;
        for i in -2000..=12000 {
            let v = i as f64 / 8.0;
            let o = get(v);
            assert!(o >= prev, "{key}：输入 {v} 输出 {o} 比前一个 {prev} 小");
            prev = o;
        }
    }
}

fn banned() -> Vec<String> {
    vec![["剪", "映"].concat(), ["jian", "ying"].concat(), ["cap", "cut"].concat(), ["open", "film"].concat(), ["必", "剪"].concat(), ["快", "影"].concat(), ["pre", "miere"].concat(), ["final", " cut"].concat(), ["da", "vinci"].concat()]
}

#[test]
fn user_visible_catalog_text_never_names_a_competitor() {
    let c = catalog::catalog();
    let all = c.transitions.iter().chain(&c.effects).chain(&c.filters).chain(&c.looks).chain(&c.animations);
    let bad = banned();
    let mut n = 0;
    for x in all {
        let mut texts: Vec<String> = vec![x.id.into(), x.name.into(), x.name_en.into(), x.group.into(), x.group_name.into(), x.group_name_en.into()];
        texts.extend(x.about.map(String::from));
        texts.extend(x.about_en.map(String::from));
        texts.extend(x.overlay.map(String::from));
        texts.extend(x.motions.iter().map(|s| s.to_string()));
        for p in &x.params {
            texts.extend([p.key.to_string(), p.name.to_string(), p.name_en.to_string()]);
        }
        for t in &texts {
            let low = t.to_lowercase();
            for b in &bad {
                assert!(!low.contains(b.as_str()), "清单里 {} 的文字 {t:?} 带了别家的名字 {b:?}", x.id);
            }
        }
        n += 1;
    }
    assert!(n >= 120, "清单条数 {n}");
    let json: serde_json::Value = serde_json::from_str(&catalog::catalog_json()).unwrap();
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.remove("aliases");
                m.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut j = json;
    strip(&mut j);
    let text = j.to_string().to_lowercase();
    for b in &bad {
        assert!(!text.contains(b.as_str()), "清单 JSON（去掉别名后）里还有 {b:?}");
    }
    for (k, v) in yunxin_render_fx::en::NAMES.iter().chain(yunxin_render_fx::en::GROUPS).chain(yunxin_render_fx::en::PARAMS).chain(yunxin_render_fx::en::ABOUT) {
        let low = format!("{k} {v}").to_lowercase();
        for b in &bad {
            assert!(!low.contains(b.as_str()), "英文表里 {k:?} → {v:?} 带了别家的名字");
        }
    }
}

#[test]
fn catalog_ids_are_unique_and_params_agree_with_the_clamps() {
    use std::collections::{BTreeMap, HashSet};
    let c = catalog::catalog();
    let mut seen = HashSet::new();
    for id in c.transitions.iter().chain(&c.effects).chain(&c.filters).chain(&c.looks).map(|x| x.id) {
        assert!(seen.insert(id), "编号 {id} 在转场、特效、滤镜、风格之间重复了");
    }
    let mut anim_ids = HashSet::new();
    for a in &c.animations {
        assert!(anim_ids.insert(a.id), "动画编号 {} 重复", a.id);
        assert!(a.duration_ms.unwrap_or(0) > 0 && a.slot.is_some(), "动画 {} 没有时长或位置", a.id);
    }
    for x in c.transitions.iter().chain(&c.effects).chain(&c.filters).chain(&c.looks).chain(&c.animations) {
        assert!(!x.id.is_empty() && !x.name.is_empty() && !x.group_name.is_empty(), "{:?} 缺名字", x.id);
        for p in &x.params {
            assert!(p.min.is_finite() && p.max.is_finite() && p.default.is_finite(), "{} 的参数 {} 不是有限数", x.id, p.key);
            assert!(p.min <= p.default && p.default <= p.max, "{} 的参数 {} 默认值 {} 不在 {}–{} 里", x.id, p.key, p.default, p.min, p.max);
        }
    }
    for e in &c.effects {
        for p in &e.params {
            let probe = |v: f64| {
                let m: BTreeMap<String, f64> = [(p.key.to_string(), v)].into();
                let q = EffectParams::from_map(&m);
                match p.key {
                    "speed" => q.speed,
                    "seed" => q.seed as f32,
                    _ => q.intensity,
                }
            };
            assert_eq!((probe(-1e6), probe(1e6)), (p.min, p.max), "{} 的参数 {}：清单范围和 from_map 夹的范围不一样", e.id, p.key);
            let d = EffectParams::default();
            let def = match p.key {
                "speed" => d.speed,
                "seed" => d.seed as f32,
                _ => d.intensity,
            };
            assert_eq!(p.default, def, "{} 的参数 {} 清单默认值和 EffectParams::default 不同", e.id, p.key);
        }
    }
    for t in TRANSITIONS {
        for key in [t.id.to_string(), format!("yx-{}", t.id), format!("transitions/yx-{}", t.id)] {
            assert_eq!(transitions::find(&key).map(|x| x.id), Some(t.id), "按 {key} 找不回转场");
        }
        if let Some(j) = t.jianying {
            assert_eq!(transitions::find(j).map(|x| x.id), Some(t.id), "别名 {j} 找到别的转场去了");
        }
    }
    for e in EFFECTS {
        for key in [e.id.to_string(), format!("yx-{}", e.id), format!("effects/yx-{}", e.id)] {
            assert_eq!(effects::find(&key).map(|x| x.id), Some(e.id), "按 {key} 找不回特效");
        }
    }
    for a in ANIMS {
        for key in [a.id.to_string(), format!("yx-{}", a.id), format!("motions/yx-{}", a.id)] {
            assert_eq!(anims::find(&key).map(|x| x.id), Some(a.id), "按 {key} 找不回动画");
        }
    }
    for f in FILTERS {
        for key in [f.id.to_string(), format!("yx-{}", f.id), format!("filters/yx-{}", f.id)] {
            assert_eq!(filters::find(&key).map(|x| x.id), Some(f.id), "按 {key} 找不回滤镜");
        }
    }
    for l in LOOKS {
        assert_eq!(filters::find_look(l.id).map(|x| x.id), Some(l.id));
        assert_eq!(filters::find_look(l.id.strip_prefix("look-").unwrap()).map(|x| x.id), Some(l.id));
        let e = effects::find(l.id).unwrap_or_else(|| panic!("风格 {} 没有同名的上层特效", l.id));
        assert_eq!(e.group, "look");
    }
    for e in EFFECTS.iter().filter(|e| e.group == "look") {
        assert!(filters::find_look(e.id).is_some(), "上层特效 {} 没有对应的风格", e.id);
    }
}

fn all_grades(amount: f32) -> Vec<(String, Grade)> {
    let mut v: Vec<(String, Grade)> = FILTERS.iter().map(|f| (f.id.to_string(), Grade::filter(f, amount))).collect();
    v.extend(LOOKS.iter().map(|l| (l.id.to_string(), Grade::look(l, amount))));
    v
}

#[test]
fn curve17_is_monotone_bounded_and_pinned_to_its_ends() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let mut p = [0f32; 5];
        for v in p.iter_mut() {
            *v = r.f(0.0, 1.0);
        }
        p.sort_by(|a, b| a.total_cmp(b));
        if seed % 5 == 0 {
            p[0] = 0.0;
            p[4] = 1.0;
        }
        let c = filters::curve17(&p);
        let why = format!("seed {seed} {p:?} -> {c:?}");
        assert!(c.iter().all(|v| (0.0..=1.0).contains(v)), "{why}");
        assert!(c.windows(2).all(|w| w[1] >= w[0]), "{why}：不单调");
        assert!((c[0] - p[0]).abs() <= 0.0006 && (c[16] - p[4]).abs() <= 0.0006, "{why}：头尾对不上");
    }
}

#[test]
fn grades_are_identity_at_zero_in_range_and_continuous_in_amount() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let c = [r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0)];
        let k = r.f(0.0, 1.0);
        for (name, _) in all_grades(0.0) {
            let g0 = filters::grade_named(&name, 0.0).unwrap();
            let o = g0.apply(c);
            for i in 0..3 {
                assert!((o[i] - c[i]).abs() < 2e-3, "seed {seed} {name} 强度 0 改了颜色 {c:?} → {o:?}");
            }
            let g = filters::grade_named(&name, k).unwrap();
            let o = g.apply(c);
            assert!(o.iter().all(|v| (0.0..=1.0).contains(v)), "seed {seed} {name} k={k} {c:?} → {o:?} 出界");
            let o2 = filters::grade_named(&name, (k + 0.005).min(1.0)).unwrap().apply(c);
            for i in 0..3 {
                assert!((o2[i] - o[i]).abs() < 0.03, "seed {seed} {name}：强度 {k}→{} 颜色跳了 {o:?} → {o2:?}", k + 0.005);
            }
            let hi = filters::grade_named(&name, 7.0).unwrap().apply(c);
            let one = filters::grade_named(&name, 1.0).unwrap().apply(c);
            assert_eq!(hi, one, "seed {seed} {name}：强度 7 没夹到 1");
            let lo = filters::grade_named(&name, -3.0).unwrap().apply(c);
            assert_eq!(lo, g0.apply(c), "seed {seed} {name}：强度 -3 没夹到 0");
        }
    }
}

#[test]
fn grades_never_darken_a_channel_when_its_input_rises() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let k = if seed % 3 == 0 { 1.0 } else { r.f(0.0, 1.0) };
        let c = [r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0)];
        let ch = r.range(0, 2) as usize;
        let mut c2 = c;
        c2[ch] = (c[ch] + r.f(0.0, 0.5)).min(1.0);
        for (name, _) in all_grades(1.0) {
            let g = filters::grade_named(&name, k).unwrap();
            let (a, b) = (g.apply(c), g.apply(c2));
            let mixes = FILTERS.iter().any(|f| f.id == name && f.group == "mono") || name == "look-mono" || name == "look-cyber" || name == "hill";
            if !mixes {
                assert!(b[ch] >= a[ch] - 1e-4, "seed {seed} {name} k={k}：通道 {ch} 输入 {c:?} → {c2:?}，输出 {a:?} → {b:?} 变暗了");
            }
        }
    }
}

#[test]
fn baked_cube_agrees_with_the_direct_grade() {
    let mut worst = 0f32;
    for (si, (name, _)) in all_grades(1.0).into_iter().enumerate() {
        for seed in 1..=40u64 {
            let mut r = Rng::new(seed * 1000 + si as u64);
            let k = if seed % 2 == 0 { 1.0 } else { r.f(0.2, 1.0) };
            let g = filters::grade_named(&name, k).unwrap();
            let cube = g.cube(CUBE_SIZE);
            assert_eq!(cube.table.len(), (CUBE_SIZE * CUBE_SIZE * CUBE_SIZE) as usize);
            for _ in 0..30 {
                let c = [r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0)];
                let (a, b) = (g.apply(c), cube.sample(c));
                for i in 0..3 {
                    worst = worst.max((a[i] - b[i]).abs());
                    assert!((a[i] - b[i]).abs() <= 0.02, "{name} k={k} {c:?}：直接算 {a:?} 查表 {b:?}");
                }
            }
            let k1 = (CUBE_SIZE - 1) as f32;
            for _ in 0..10 {
                let (i, j, l) = (r.range(0, 32) as u32, r.range(0, 32) as u32, r.range(0, 32) as u32);
                let c = [i as f32 / k1, j as f32 / k1, l as f32 / k1];
                let (a, b) = (g.apply(c), cube.sample(c));
                for m in 0..3 {
                    assert!((a[m] - b[m]).abs() < 1e-4, "{name}：格点 {c:?} 直接算 {a:?} 查表 {b:?}");
                }
            }
        }
    }
    eprintln!("查表和直接算最多差 {worst:.4}");
}

#[test]
fn cube_size_and_sampling_are_total() {
    let g = Grade::identity();
    for n in [0u32, 1, 2, 3, 17, 129, 130, 1000] {
        if n > 130 {
            continue;
        }
        let c = g.cube(n);
        assert_eq!(c.size, n.clamp(2, 129));
        assert_eq!(c.table.len(), (c.size * c.size * c.size) as usize);
        for seed in 1..=50u64 {
            let mut r = Rng::new(seed);
            let x = [r.f(-3.0, 4.0), r.f(-3.0, 4.0), r.f(-3.0, 4.0)];
            let clamped = x.map(|v| v.clamp(0.0, 1.0));
            assert_eq!(c.sample(x), c.sample(clamped), "n={n} {x:?}：越界输入没夹");
            let o = c.sample(clamped);
            for i in 0..3 {
                assert!((o[i] - clamped[i]).abs() < 1e-4, "n={n}：恒等表查 {clamped:?} 得 {o:?}");
            }
        }
    }
}

#[test]
fn then_grade_reduces_to_the_grade_when_the_lut_is_identity_or_off() {
    let id = Grade::identity().cube(17);
    for seed in 1..=200u64 {
        let mut r = Rng::new(seed);
        let name: Vec<String> = all_grades(1.0).into_iter().map(|x| x.0).collect();
        let name = &name[r.range(0, name.len() as i64 - 1) as usize];
        let g = filters::grade_named(name, r.f(0.3, 1.0)).unwrap();
        let strength = r.f(-1.0, 2.0);
        let both = id.then_grade(strength, &g, 17);
        let g_only = id.then_grade(0.0, &g, 17);
        let ident = Grade::identity().cube(17);
        let inv = Cube { table: ident.table.iter().map(|c| c.map(|v| 1.0 - v)).collect(), ..ident.clone() };
        let off = inv.then_grade(0.0, &g, 17);
        let neg = inv.then_grade(-5.0, &g, 17);
        for _ in 0..8 {
            let c = [r.f(0.0, 1.0), r.f(0.0, 1.0), r.f(0.0, 1.0)];
            let want = g.apply(c);
            for (label, cube) in [("恒等LUT", &both), ("强度0", &g_only), ("反相LUT强度0", &off), ("反相LUT强度-5", &neg)] {
                let got = cube.sample(c);
                for i in 0..3 {
                    assert!((got[i] - want[i]).abs() < 0.02, "seed {seed} {name} {label} 强度 {strength}：{c:?} 想要 {want:?} 实得 {got:?}");
                }
            }
        }
    }
}

use yunxin_render_fx::gpu::Gpu;
use yunxin_render_fx::FxRenderer;

struct Rig {
    gpu: Gpu,
    fx: FxRenderer,
}

impl Rig {
    fn new() -> Option<Rig> {
        let gpu = Gpu::new().map_err(|e| eprintln!("没有 GPU，跳过：{e}")).ok()?;
        let fx = FxRenderer::new(&gpu.device, yunxin_render_fx::gpu::FORMAT);
        Some(Rig { gpu, fx })
    }
    fn view(&self, n: u32, rgba: &[u8]) -> wgpu::TextureView {
        self.gpu.upload(n, n, rgba).create_view(&Default::default())
    }
    fn draw(&self, n: u32, f: impl FnOnce(&FxRenderer, &mut wgpu::CommandEncoder, &wgpu::TextureView)) -> Vec<u8> {
        let target = self.gpu.texture(n, n);
        let view = target.create_view(&Default::default());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        f(&self.fx, &mut enc, &view);
        self.gpu.queue.submit([enc.finish()]);
        self.gpu.download(&target)
    }
}

fn random_picture(r: &mut Rng, n: u32) -> Vec<u8> {
    let (a, b, c) = (r.range(1, 7) as u32, r.range(1, 7) as u32, r.range(0, 255) as u32);
    (0..n * n).flat_map(|i| [((i % n) * a * 8 % 256) as u8, ((i / n) * b * 8 % 256) as u8, ((i * 3 + c) % 256) as u8, 255]).collect()
}

#[test]
fn effects_keep_opaque_pictures_opaque_and_are_stateless() {
    let Some(rig) = Rig::new() else { return };
    let n = 24;
    for (i, e) in EFFECTS.iter().enumerate() {
        for seed in 1..=8u64 {
            let mut r = Rng::new(seed * 100 + i as u64);
            let pic = random_picture(&mut r, n);
            let v = rig.view(n, &pic);
            let t = match seed % 4 {
                0 => r.f(0.0, 10_000.0),
                1 => 0.0,
                _ => r.f(0.0, 30.0),
            };
            let params = EffectParams { intensity: r.f(0.0, 1.0), speed: r.f(0.25, 4.0), seed: r.range(0, 999) as u32 };
            let a = rig.draw(n, |fx, enc, o| fx.effect(enc, e, t, &params, None, &v, o, (n, n)));
            let other = &EFFECTS[(i + 5) % EFFECTS.len()];
            let _ = rig.draw(n, |fx, enc, o| fx.effect(enc, other, 3.3, &EffectParams::default(), None, &v, o, (n, n)));
            let b = rig.draw(n, |fx, enc, o| fx.effect(enc, e, t, &params, None, &v, o, (n, n)));
            let why = format!("特效 {} t={t} 参数 {params:?}", e.id);
            assert_eq!(a, b, "{why}：中间画过别的特效后结果变了");
            for p in a.chunks(4) {
                assert!(p[3] >= 254, "{why}：不透明的画面画完 alpha 变成 {}", p[3]);
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3], "{why}：不是合法的预乘 {p:?}");
            }
            let off = rig.draw(n, |fx, enc, o| fx.effect(enc, e, t, &EffectParams { intensity: 0.0, ..params }, None, &v, o, (n, n)));
            let worst = off.iter().zip(&pic).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
            assert!(worst <= 1, "{why}：强度 0 还改了画面 {worst}");
        }
    }
}

#[test]
fn transitions_draw_valid_premultiplied_pixels_and_hit_both_ends() {
    let Some(rig) = Rig::new() else { return };
    let n = 24;
    for (i, tr) in TRANSITIONS.iter().enumerate() {
        for seed in 1..=12u64 {
            let mut r = Rng::new(seed * 31 + i as u64);
            let (pa, pb) = (random_picture(&mut r, n), random_picture(&mut r, n));
            let (va, vb) = (rig.view(n, &pa), rig.view(n, &pb));
            let p = match seed % 6 {
                0 => 0.0,
                1 => 1.0,
                2 => r.f(-1.0, 0.0),
                3 => r.f(1.0, 2.0),
                _ => r.f(0.0, 1.0),
            };
            let out = rig.draw(n, |fx, enc, o| fx.transition(enc, tr, p, r.range(0, 999) as u32, &va, &vb, o, (n, n)));
            for px in out.chunks(4) {
                assert!(px[0] <= px[3].saturating_add(1) && px[1] <= px[3].saturating_add(1) && px[2] <= px[3].saturating_add(1), "转场 {} p={p}：不是合法的预乘 {px:?}", tr.id);
            }
            if p <= 0.0 {
                let worst = out.iter().zip(&pa).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                assert!(worst <= 2, "转场 {} p={p}：开头不是前一个镜头（差 {worst}）", tr.id);
            }
            if p >= 1.0 {
                let worst = out.iter().zip(&pb).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                assert!(worst <= 2, "转场 {} p={p}：结尾不是后一个镜头（差 {worst}）", tr.id);
            }
        }
    }
}

#[test]
fn gpu_grade_agrees_with_cpu_on_random_pictures_and_strengths() {
    let Some(rig) = Rig::new() else { return };
    let n = 24;
    let mut worst = 0f32;
    for (i, name) in FILTERS.iter().map(|f| f.id).chain(LOOKS.iter().map(|l| l.id)).enumerate() {
        for seed in 1..=6u64 {
            let mut r = Rng::new(seed * 77 + i as u64);
            let pic = random_picture(&mut r, n);
            let v = rig.view(n, &pic);
            let k = if seed == 1 { 0.0 } else if seed == 2 { 1.0 } else { r.f(0.0, 1.0) };
            let g = filters::grade_named(name, k).unwrap();
            let out = rig.draw(n, |fx, enc, o| fx.grade(enc, &g, &v, o, (n, n)));
            for (src, dst) in pic.chunks(4).zip(out.chunks(4)) {
                let want = g.apply([src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0]);
                for c in 0..3 {
                    let d = (want[c] * 255.0 - dst[c] as f32).abs();
                    worst = worst.max(d);
                    assert!(d <= 2.0, "{name} 强度 {k}：{src:?} → GPU {dst:?} CPU {want:?}");
                }
            }
            if k == 0.0 && filters::find(name).is_some() {
                let named = rig.draw(n, |fx, enc, o| {
                    assert!(fx.filter_named(enc, name, 0.0, 0.0, &v, o, (n, n)));
                });
                let d = named.iter().zip(&pic).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                assert!(d <= 2, "{name}：强度 0 按名字画还改了画面 {d}");
            }
        }
    }
    eprintln!("GPU 和 CPU 调色最多差 {worst}");
}

#[test]
fn layer_blur_of_a_flat_picture_keeps_every_pixel_and_alpha() {
    let Some(rig) = Rig::new() else { return };
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(8, 90) as u32, r.range(8, 90) as u32);
        let col = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
        let tex = rig.gpu.upload(w, h, &[col[0], col[1], col[2], 255].repeat((w * h) as usize));
        let v = tex.create_view(&Default::default());
        let sigma = if seed % 5 == 0 { r.f(40.0, 70.0) } else { r.f(0.0, 40.0) };
        let s = LayerState { blur: sigma, scale: if seed % 2 == 0 { 1.0 } else { r.f(1.0, 1.6) }, ..Default::default() };
        let target = rig.gpu.texture(w, h);
        let tv = target.create_view(&Default::default());
        let mut enc = rig.gpu.device.create_command_encoder(&Default::default());
        rig.fx.layer(&mut enc, &s, &v, &tv, (w, h));
        rig.gpu.queue.submit([enc.finish()]);
        let out = rig.gpu.download(&target);
        for (i, p) in out.chunks(4).enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            assert!(p[3] >= 253, "seed {seed} {w}×{h} σ={sigma} 缩放 {}：({x},{y}) alpha {}", s.scale, p[3]);
            for ch in 0..3 {
                assert!(p[ch].abs_diff(col[ch]) <= 3, "seed {seed} {w}×{h} σ={sigma} 缩放 {}：({x},{y}) 通道 {ch} 是 {}，应该是 {}", s.scale, p[ch], col[ch]);
            }
        }
    }
}
