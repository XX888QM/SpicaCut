
use crate::ease::{Ease, EASE_IN_OUT, EASE_OUT, IN, OUT};
use crate::layer::{Clip, Kf, LayerState, Motion, P};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    In,
    Out,
    Loop,
}

#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub id: &'static str,
    pub name: &'static str,
    pub slot: Slot,
    pub ms: u32,
    pub jianying: bool,
    pub sticker: bool,
    pub motion: Motion,
}

const fn a(id: &'static str, name: &'static str, slot: Slot, ms: u32, kf: &'static [Kf], ease: Ease, clip: Clip) -> Anim {
    Anim { id, name, slot, ms, jianying: false, sticker: false, motion: Motion { kf, ease, clip } }
}
const fn jy(x: Anim) -> Anim {
    Anim { jianying: true, ..x }
}
const fn st(x: Anim) -> Anim {
    Anim { sticker: true, ..x }
}
const N: Clip = Clip::None;
const STICKER_EASE: Ease = Ease::Bezier(0.42, 0.0, 0.58, 1.0);

const FADE: &[(P, f32)] = &[(P::Opacity, 0.0)];
const UP: &[(P, f32)] = &[(P::Ty, 1.0)];
const DOWN: &[(P, f32)] = &[(P::Ty, -1.0)];
const LEFT: &[(P, f32)] = &[(P::Tx, -1.0)];
const RIGHT: &[(P, f32)] = &[(P::Tx, 1.0)];
const GROW: &[(P, f32)] = &[(P::Opacity, 0.0), (P::Scale, 0.6)];
const SHRINK: &[(P, f32)] = &[(P::Opacity, 0.0), (P::Scale, 1.5)];
const BLUR: &[(P, f32)] = &[(P::Opacity, 0.0), (P::Blur, 30.0)];
const SPIN: &[(P, f32)] = &[(P::Opacity, 0.0), (P::Rot, -120.0), (P::Scale, 0.4)];
const FLIP: &[(P, f32)] = &[(P::Opacity, 0.0), (P::Ry, 80.0)];
const SHUT: &[(P, f32)] = &[(P::ClipK, 0.0)];
const CIRCLE_OPEN: &[(P, f32)] = &[(P::ClipK, 0.75)];
const DOORS_OPEN: &[(P, f32)] = &[(P::ClipK, 1.0)];

pub const ANIMS: &[Anim] = &[
    a("in-fade", "渐显", Slot::In, 500, &[(0.0, FADE)], OUT, N),
    a("in-up", "从下滑入", Slot::In, 600, &[(0.0, UP)], OUT, N),
    a("in-down", "从上滑入", Slot::In, 600, &[(0.0, DOWN)], OUT, N),
    a("in-left", "从左滑入", Slot::In, 600, &[(0.0, LEFT)], OUT, N),
    a("in-right", "从右滑入", Slot::In, 600, &[(0.0, RIGHT)], OUT, N),
    a("in-grow", "放大出现", Slot::In, 500, &[(0.0, GROW)], OUT, N),
    a("in-shrink", "缩小出现", Slot::In, 600, &[(0.0, SHRINK)], OUT, N),
    a("in-blur", "由虚变实", Slot::In, 700, &[(0.0, BLUR)], OUT, N),
    a("in-spin", "转着进来", Slot::In, 700, &[(0.0, SPIN)], OUT, N),
    a("in-flip", "翻进来", Slot::In, 600, &[(0.0, FLIP)], OUT, N),
    a("in-circle", "圆形展开", Slot::In, 700, &[(0.0, SHUT), (1.0, CIRCLE_OPEN)], OUT, Clip::Circle),
    a("in-curtain", "拉开", Slot::In, 600, &[(0.0, SHUT), (1.0, DOORS_OPEN)], OUT, Clip::Doors),
    a(
        "in-bounce",
        "弹进来",
        Slot::In,
        700,
        &[(0.0, &[(P::Opacity, 0.0), (P::Scale, 0.5)]), (0.45, &[(P::Opacity, 1.0), (P::Scale, 1.09)]), (0.68, &[(P::Scale, 0.97)]), (0.85, &[(P::Scale, 1.02)]), (1.0, &[(P::Scale, 1.0)])],
        EASE_OUT,
        N,
    ),
    a("out-fade", "渐隐", Slot::Out, 500, &[(1.0, FADE)], IN, N),
    a("out-up", "向下滑出", Slot::Out, 600, &[(1.0, UP)], IN, N),
    a("out-down", "向上滑出", Slot::Out, 600, &[(1.0, DOWN)], IN, N),
    a("out-left", "向左滑出", Slot::Out, 600, &[(1.0, LEFT)], IN, N),
    a("out-right", "向右滑出", Slot::Out, 600, &[(1.0, RIGHT)], IN, N),
    a("out-grow", "缩小消失", Slot::Out, 500, &[(1.0, GROW)], IN, N),
    a("out-shrink", "放大消失", Slot::Out, 600, &[(1.0, SHRINK)], IN, N),
    a("out-blur", "由实变虚", Slot::Out, 700, &[(1.0, BLUR)], IN, N),
    a("out-spin", "转着出去", Slot::Out, 700, &[(1.0, SPIN)], IN, N),
    a("out-flip", "翻出去", Slot::Out, 600, &[(1.0, FLIP)], IN, N),
    a("out-circle", "圆形收起", Slot::Out, 700, &[(0.0, CIRCLE_OPEN), (1.0, SHUT)], IN, Clip::Circle),
    a("out-curtain", "合上", Slot::Out, 600, &[(0.0, DOORS_OPEN), (1.0, SHUT)], IN, Clip::Doors),
    a("loop-push", "慢慢推近", Slot::Loop, 6000, &[(0.0, &[(P::Scale, 1.0)]), (0.5, &[(P::Scale, 1.1)]), (1.0, &[(P::Scale, 1.0)])], EASE_IN_OUT, N),
    a("loop-float", "漂浮", Slot::Loop, 3000, &[(0.0, &[(P::Ty, 0.0)]), (0.5, &[(P::Ty, -0.016)]), (1.0, &[(P::Ty, 0.0)])], EASE_IN_OUT, N),
    a("loop-sway", "摇摆", Slot::Loop, 2400, &[(0.0, &[(P::Rot, -2.0)]), (0.5, &[(P::Rot, 2.0)]), (1.0, &[(P::Rot, -2.0)])], EASE_IN_OUT, N),
    a(
        "loop-beat",
        "心跳",
        Slot::Loop,
        1000,
        &[(0.0, &[(P::Scale, 1.0)]), (0.15, &[(P::Scale, 1.06)]), (0.3, &[(P::Scale, 1.0)]), (0.42, &[(P::Scale, 1.04)]), (0.6, &[(P::Scale, 1.0)]), (1.0, &[(P::Scale, 1.0)])],
        EASE_IN_OUT,
        N,
    ),
    a(
        "loop-shake",
        "抖动",
        Slot::Loop,
        400,
        &[
            (0.0, &[(P::Tx, 0.0), (P::Ty, 0.0)]),
            (0.2, &[(P::Tx, -0.006), (P::Ty, 0.003)]),
            (0.4, &[(P::Tx, 0.005), (P::Ty, -0.004)]),
            (0.6, &[(P::Tx, -0.004), (P::Ty, -0.003)]),
            (0.8, &[(P::Tx, 0.006), (P::Ty, 0.004)]),
            (1.0, &[(P::Tx, 0.0), (P::Ty, 0.0)]),
        ],
        Ease::Linear,
        N,
    ),
    a("loop-blink", "一明一暗", Slot::Loop, 1600, &[(0.0, &[(P::Opacity, 1.0)]), (0.5, &[(P::Opacity, 0.35)]), (1.0, &[(P::Opacity, 1.0)])], EASE_IN_OUT, N),
    jy(a("in-swing", "摇摆进入", Slot::In, 800, &[(0.0, &[(P::Opacity, 0.0), (P::Rot, -20.0)]), (0.4, &[(P::Opacity, 1.0), (P::Rot, 10.0)]), (0.7, &[(P::Rot, -4.0)]), (1.0, &[(P::Rot, 0.0)])], EASE_IN_OUT, N)),
    jy(a("in-drop", "向下甩入", Slot::In, 600, &[(0.0, &[(P::Opacity, 0.0), (P::Ty, -0.35), (P::Blur, 12.0)]), (0.5, &[(P::Opacity, 1.0)]), (1.0, &[(P::Ty, 0.0), (P::Blur, 0.0)])], OUT, N)),
    jy(a("out-swing", "摇摆退出", Slot::Out, 800, &[(0.0, &[(P::Rot, 0.0)]), (0.3, &[(P::Rot, 6.0)]), (0.6, &[(P::Opacity, 1.0), (P::Rot, -10.0)]), (1.0, &[(P::Opacity, 0.0), (P::Rot, 20.0)])], EASE_IN_OUT, N)),
    jy(a("out-pop", "弹出消失", Slot::Out, 500, &[(0.0, &[(P::Scale, 1.0)]), (0.3, &[(P::Scale, 1.08), (P::Opacity, 1.0)]), (1.0, &[(P::Scale, 0.2), (P::Opacity, 0.0)])], IN, N)),
    jy(a("loop-pulse", "脉冲", Slot::Loop, 800, &[(0.0, &[(P::Scale, 1.0)]), (0.5, &[(P::Scale, 1.08)]), (1.0, &[(P::Scale, 1.0)])], EASE_IN_OUT, N)),
    jy(a("loop-rotate", "旋转", Slot::Loop, 4000, &[(0.0, &[(P::Rot, 0.0)]), (1.0, &[(P::Rot, 360.0)])], Ease::Linear, N)),
    jy(a("loop-pendulum", "钟摆", Slot::Loop, 1600, &[(0.0, &[(P::Rot, -8.0)]), (0.5, &[(P::Rot, 8.0)]), (1.0, &[(P::Rot, -8.0)])], EASE_IN_OUT, N)),
    st(a("sticker-pop", "弹出", Slot::In, 450, &[(0.0, &[(P::Opacity, 0.0), (P::Scale, 0.4)]), (0.65, &[(P::Opacity, 1.0), (P::Scale, 1.1)]), (1.0, &[(P::Scale, 1.0)])], OUT, N)),
    st(a("sticker-draw", "一笔画出", Slot::In, 600, &[(0.0, SHUT), (1.0, DOORS_OPEN)], Ease::Bezier(0.5, 0.0, 0.3, 1.0), Clip::Wipe)),
    st(a("sticker-float", "漂", Slot::Loop, 2000, &[(0.0, &[(P::Ty, -0.03)]), (0.5, &[(P::Ty, 0.04)]), (1.0, &[(P::Ty, -0.03)])], STICKER_EASE, N)),
    st(a("sticker-bounce", "跳", Slot::Loop, 1000, &[(0.0, &[(P::Ty, 0.0)]), (0.5, &[(P::Ty, -0.06)]), (1.0, &[(P::Ty, 0.0)])], STICKER_EASE, N)),
    st(a("sticker-wiggle", "晃", Slot::Loop, 1200, &[(0.0, &[(P::Rot, -5.0)]), (0.5, &[(P::Rot, 5.0)]), (1.0, &[(P::Rot, -5.0)])], STICKER_EASE, N)),
    st(a("sticker-pulse", "一大一小", Slot::Loop, 1100, &[(0.0, &[(P::Scale, 1.0)]), (0.5, &[(P::Scale, 1.07)]), (1.0, &[(P::Scale, 1.0)])], STICKER_EASE, N)),
    st(a("sticker-spin", "转", Slot::Loop, 6000, &[(1.0, &[(P::Rot, 360.0)])], Ease::Linear, N)),
];

pub fn find(id: &str) -> Option<&'static Anim> {
    let id = id.trim_start_matches("motions/").trim_start_matches("yx-");
    ANIMS.iter().find(|x| x.id == id || (x.sticker && x.id.strip_prefix("sticker-") == Some(id)))
}

pub fn state(name: &str, progress: f32) -> LayerState {
    find(name).map_or(LayerState::default(), |a| a.motion.at(progress))
}

pub fn combined<'a>(anims: impl IntoIterator<Item = (&'a str, f32)>) -> LayerState {
    anims.into_iter().fold(LayerState::default(), |s, (n, p)| s.then(state(n, p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_ends_and_loops() {
        assert_eq!(ANIMS.iter().filter(|x| !x.jianying && !x.sticker).count(), 31);
        assert_eq!(find("float").unwrap().id, "sticker-float");
        assert_eq!(find("in-fade").unwrap().id, "in-fade");
        for x in ANIMS {
            let (s0, s1) = (x.motion.at(0.0), x.motion.at(1.0));
            match x.slot {
                Slot::In => assert!(s1.opacity > 0.999 && (s1.scale - 1.0).abs() < 1e-4 && s1.tx == 0.0 && s1.ty == 0.0 && s1.rotate.abs() < 1e-4 && (s1.clip == Clip::None || s1.clip_k >= 0.75), "{}", x.id),
                Slot::Out => assert!(s0.opacity > 0.999 && (s0.scale - 1.0).abs() < 1e-4 && s0.rotate.abs() < 1e-4, "{}", x.id),
                Slot::Loop => assert!((s0.scale - s1.scale).abs() < 1e-4 && (s0.rotate - s1.rotate).rem_euclid(360.0) < 1e-3 && (s0.opacity - s1.opacity).abs() < 1e-4, "{}", x.id),
            }
        }
        let c = combined([("in-fade", 0.0), ("loop-pulse", 0.5)]);
        assert!(c.opacity < 1e-4 && (c.scale - 1.08).abs() < 1e-4);
        assert_eq!(state("没有这个", 0.3), LayerState::default());
    }
}
