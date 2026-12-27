
use crate::ease::{Ease, EASE_IN, EASE_IN_OUT, EASE_OUT, SWIFT};
use crate::layer::{Clip, LayerState, Motion, P};

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Dissolve,
    Dip(bool),
    Lap {
        a: Motion,
        b: Motion,
    },
    Turn {
        a: Motion,
        b: Motion,
    },
    Page(u32),
    Special(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub ms: u32,
    pub jianying: Option<&'static str>,
    pub kind: Kind,
}

pub const GROUPS: &[(&str, &str)] = &[("basic", "基础"), ("move", "运镜"), ("shape", "形状"), ("light", "光影"), ("graphic", "图形"), ("common", "常用")];

const fn m(kf: &'static [crate::layer::Kf], ease: Ease) -> Motion {
    Motion { kf, ease, clip: Clip::None }
}
const fn clip(kf: &'static [crate::layer::Kf], ease: Ease, clip: Clip) -> Motion {
    Motion { kf, ease, clip }
}
const fn lap(a: Motion, b: Motion) -> Kind {
    Kind::Lap { a, b }
}
const fn turn(a: &'static [crate::layer::Kf], b: &'static [crate::layer::Kf]) -> Kind {
    Kind::Turn { a: m(a, EASE_IN), b: m(b, EASE_OUT) }
}
const BOUNCE: Ease = Ease::Bezier(0.4, 0.0, 0.7, 1.0);
const STAR: Ease = Ease::Bezier(0.5, 0.0, 0.6, 1.0);
const OPEN: &[crate::layer::Kf] = &[(0.0, &[(P::ClipK, 0.0)]), (1.0, &[(P::ClipK, 1.0)])];
const fn t(id: &'static str, name: &'static str, group: &'static str, ms: u32, jianying: Option<&'static str>, kind: Kind) -> Transition {
    Transition { id, name, group, ms, jianying, kind }
}

pub const TRANSITIONS: &[Transition] = &[
    t("dissolve", "叠化", "basic", 800, Some("叠化"), Kind::Dissolve),
    t("dip-black", "闪黑", "basic", 1000, Some("闪黑"), Kind::Dip(false)),
    t("dip-white", "闪白", "basic", 1000, Some("闪白"), Kind::Dip(true)),
    t("soft", "柔焦叠化", "basic", 800, None, lap(m(&[(1.0, &[(P::Blur, 26.0)])], EASE_IN_OUT), m(&[(0.0, &[(P::Opacity, 0.0), (P::Blur, 26.0)])], EASE_IN_OUT))),
    t("expose", "过曝", "basic", 560, None, turn(&[(1.0, &[(P::Bright, 3.4), (P::Sat, 0.4)])], &[(0.0, &[(P::Bright, 3.4), (P::Sat, 0.4)])])),
    t("push-left", "向左推", "move", 600, Some("左移"), lap(m(&[(1.0, &[(P::Tx, -1.0)])], SWIFT), m(&[(0.0, &[(P::Tx, 1.0)])], SWIFT))),
    t("push-up", "向上推", "move", 600, Some("上移"), lap(m(&[(1.0, &[(P::Ty, -1.0)])], SWIFT), m(&[(0.0, &[(P::Ty, 1.0)])], SWIFT))),
    t("cover", "盖上来", "move", 600, None, lap(m(&[(1.0, &[(P::Tx, -0.18), (P::Scale, 0.94), (P::Bright, 0.45)])], SWIFT), m(&[(0.0, &[(P::Tx, 1.0)])], SWIFT))),
    t(
        "through",
        "穿过去",
        "move",
        700,
        None,
        lap(m(&[(1.0, &[(P::Opacity, 0.0), (P::Scale, 2.6), (P::Blur, 14.0)])], SWIFT), m(&[(0.0, &[(P::Opacity, 0.0), (P::Scale, 0.55)]), (0.45, &[(P::Opacity, 1.0)])], SWIFT)),
    ),
    t(
        "whirl",
        "旋进去",
        "move",
        750,
        None,
        lap(
            m(&[(1.0, &[(P::Opacity, 0.0), (P::Scale, 2.2), (P::Rot, 60.0), (P::Blur, 12.0)])], SWIFT),
            m(&[(0.0, &[(P::Opacity, 0.0), (P::Scale, 0.4), (P::Rot, -70.0)]), (0.5, &[(P::Opacity, 1.0)])], SWIFT),
        ),
    ),
    t(
        "bounce",
        "落下弹住",
        "move",
        800,
        None,
        lap(
            m(&[(1.0, &[(P::Bright, 0.5)])], BOUNCE),
            m(&[(0.0, &[(P::Ty, -1.0)]), (0.58, &[(P::Ty, 0.0)]), (0.74, &[(P::Ty, -0.05)]), (0.88, &[(P::Ty, 0.0)]), (0.94, &[(P::Ty, -0.012)]), (1.0, &[(P::Ty, 0.0)])], BOUNCE),
        ),
    ),
    t("flip", "翻个面", "move", 640, None, turn(&[(1.0, &[(P::Ry, -90.0), (P::Bright, 0.5)])], &[(0.0, &[(P::Ry, 90.0), (P::Bright, 0.5)])])),
    t(
        "jolt",
        "震一下",
        "move",
        680,
        None,
        turn(
            &[(1.0, &[(P::Scale, 1.12), (P::Blur, 5.0)])],
            &[
                (0.0, &[(P::Tx, -0.03), (P::Ty, 0.014), (P::Scale, 1.16), (P::Blur, 9.0)]),
                (0.22, &[(P::Tx, 0.024), (P::Ty, -0.012), (P::Blur, 4.0)]),
                (0.44, &[(P::Tx, -0.015), (P::Ty, -0.008), (P::Blur, 0.0)]),
                (0.66, &[(P::Tx, 0.009), (P::Ty, 0.005)]),
                (1.0, &[(P::Tx, 0.0), (P::Ty, 0.0), (P::Scale, 1.0)]),
            ],
        ),
    ),
    t("circle", "圆形展开", "shape", 600, Some("圆形"), lap(m(&[(1.0, &[(P::Scale, 1.06)])], SWIFT), clip(&[(0.0, &[(P::ClipK, 0.0)]), (1.0, &[(P::ClipK, 0.75)])], SWIFT, Clip::Circle))),
    t("diamond", "菱形展开", "shape", 600, None, lap(m(&[(1.0, &[(P::Scale, 1.06)])], SWIFT), clip(OPEN, SWIFT, Clip::Diamond))),
    t(
        "star",
        "星星展开",
        "shape",
        800,
        None,
        lap(m(&[(1.0, &[(P::Bright, 0.6)])], STAR), clip(&[(0.0, &[(P::ClipK, 0.0), (P::Rot, -30.0)]), (1.0, &[(P::ClipK, 2.6), (P::Rot, 0.0)])], STAR, Clip::Star)),
    ),
    t("slash", "斜着划开", "shape", 600, None, lap(m(&[(1.0, &[(P::Tx, 0.06)])], SWIFT), clip(OPEN, SWIFT, Clip::Slash))),
    t("blinds", "百叶窗", "shape", 700, Some("百叶窗"), lap(m(&[(1.0, &[(P::Bright, 0.7)])], EASE_IN_OUT), clip(&[(0.0, &[(P::ClipK, 0.0)]), (1.0, &[(P::ClipK, 1.02)])], EASE_IN_OUT, Clip::Blinds))),
    t("clock", "转一圈", "shape", 900, None, lap(m(&[(1.0, &[(P::Bright, 0.75)])], Ease::Linear), clip(OPEN, Ease::Linear, Clip::Clock))),
    t("doors", "左右拉开", "shape", 600, None, lap(m(&[(1.0, &[(P::Scale, 1.1)])], SWIFT), clip(OPEN, SWIFT, Clip::Doors))),
    t("flare", "漏光闪过", "light", 900, None, Kind::Page(2)),
    t("iris", "快门", "light", 700, None, Kind::Page(3)),
    t("mist", "云雾", "light", 1300, None, Kind::Page(4)),
    t("stripes", "三色彩条", "graphic", 1000, None, Kind::Page(5)),
    t("dots", "波点", "graphic", 1000, None, Kind::Page(6)),
    t("tiles", "小方块", "graphic", 900, None, Kind::Page(7)),
    t("glitch", "信号故障", "graphic", 600, None, Kind::Page(8)),
    t(
        "zoom-in",
        "推近",
        "common",
        600,
        Some("推近"),
        lap(m(&[(1.0, &[(P::Scale, 2.0), (P::Blur, 20.0)])], EASE_IN_OUT), m(&[(0.0, &[(P::Scale, 0.7), (P::Blur, 10.0), (P::Opacity, 0.0)]), (0.6, &[(P::Opacity, 1.0)])], EASE_IN_OUT)),
    ),
    t(
        "zoom-out",
        "拉远",
        "common",
        600,
        Some("拉远"),
        lap(m(&[(1.0, &[(P::Scale, 0.6), (P::Blur, 16.0)])], EASE_IN_OUT), m(&[(0.0, &[(P::Scale, 1.8), (P::Blur, 16.0), (P::Opacity, 0.0)]), (0.55, &[(P::Opacity, 1.0)])], EASE_IN_OUT)),
    ),
    t("wipe", "擦除", "common", 600, Some("擦除"), lap(Motion::NONE, clip(OPEN, EASE_IN_OUT, Clip::Wipe))),
    t("page-curl", "翻页", "common", 900, Some("翻页"), Kind::Special(9)),
    t(
        "rotate",
        "旋转",
        "common",
        600,
        Some("旋转"),
        lap(
            m(&[(1.0, &[(P::Rot, 45.0), (P::Scale, 2.4), (P::Blur, 16.0)])], SWIFT),
            m(&[(0.0, &[(P::Rot, -45.0), (P::Scale, 2.4), (P::Blur, 16.0), (P::Opacity, 0.0)]), (0.6, &[(P::Opacity, 1.0)])], SWIFT),
        ),
    ),
    t("blur", "模糊", "common", 700, Some("模糊"), lap(m(&[(1.0, &[(P::Blur, 40.0)])], EASE_IN_OUT), m(&[(0.0, &[(P::Opacity, 0.0), (P::Blur, 40.0)]), (0.6, &[(P::Opacity, 1.0)])], EASE_IN_OUT))),
    t("glitch-rgb", "故障", "common", 500, Some("故障"), Kind::Special(10)),
    t("light-sweep", "光效", "common", 800, Some("光效"), Kind::Special(11)),
];

pub fn find(id: &str) -> Option<&'static Transition> {
    let id = id.trim_start_matches("transitions/").trim_start_matches("yx-");
    TRANSITIONS.iter().find(|x| x.id == id || x.jianying == Some(id))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionFrame {
    pub a: LayerState,
    pub b: LayerState,
    pub sub: u32,
    pub dip: [f32; 4],
}

pub fn frame(tr: &Transition, p: f32) -> TransitionFrame {
    let p = p.clamp(0.0, 1.0);
    let hidden = LayerState::hidden();
    let cut = |sub| TransitionFrame { a: if p < 0.5 { LayerState::default() } else { hidden }, b: if p < 0.5 { hidden } else { LayerState::default() }, sub, dip: [0.0; 4] };
    match tr.kind {
        Kind::Dissolve => TransitionFrame { a: LayerState::default(), b: LayerState { opacity: p, ..Default::default() }, sub: 0, dip: [0.0; 4] },
        Kind::Dip(white) => {
            let k = if p < 0.5 { EASE_IN_OUT.at(p * 2.0) } else { 1.0 - EASE_IN_OUT.at(p * 2.0 - 1.0) };
            let c = if white { 1.0 } else { 0.0 };
            TransitionFrame { dip: [c, c, c, k], ..cut(1) }
        }
        Kind::Lap { a, b } => TransitionFrame { a: a.at(p), b: b.at(p), sub: 0, dip: [0.0; 4] },
        Kind::Turn { a, b } => {
            if p < 0.5 {
                TransitionFrame { a: a.at(p * 2.0), b: hidden, sub: 0, dip: [0.0; 4] }
            } else {
                TransitionFrame { a: hidden, b: b.at(p * 2.0 - 1.0), sub: 0, dip: [0.0; 4] }
            }
        }
        Kind::Page(sub) | Kind::Special(sub) => cut(sub),
    }
}

pub fn poster_progress(tr: &Transition) -> f32 {
    let secs = tr.ms as f32 / 1000.0;
    match tr.kind {
        Kind::Dissolve => 0.5,
        Kind::Dip(_) => 0.3,
        Kind::Lap { .. } if matches!(tr.id, "blinds" | "clock") => 0.5,
        Kind::Lap { .. } => 0.5 - 0.02 / secs,
        Kind::Turn { .. } => 0.35,
        Kind::Page(_) | Kind::Special(_) => 0.5 - 1.0 / 3.6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_lookup() {
        assert_eq!(TRANSITIONS.iter().filter(|x| x.group != "common").count(), 27);
        assert_eq!(TRANSITIONS.len(), 35);
        assert_eq!(find("transitions/yx-push-left").unwrap().id, "push-left");
        assert_eq!(find("闪白").unwrap().id, "dip-white");
        let mut ids: Vec<_> = TRANSITIONS.iter().map(|x| x.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TRANSITIONS.len());
    }

    #[test]
    fn ends_show_a_then_b() {
        for tr in TRANSITIONS {
            let f0 = frame(tr, 0.0);
            let f1 = frame(tr, 1.0);
            assert!(f0.a.visible && (f0.a.opacity - 1.0).abs() < 1e-4, "{}", tr.id);
            assert!(!f0.b.visible || f0.b.opacity < 1e-4 || f0.b.clip_k < 1e-4 || f0.b.tx.abs() >= 1.0 || f0.b.ty.abs() >= 1.0, "{}", tr.id);
            assert!(f1.b.visible && (f1.b.opacity - 1.0).abs() < 1e-4 && (f1.b.scale - 1.0).abs() < 1e-4 && f1.b.blur < 1e-3, "{}", tr.id);
        }
    }
}
