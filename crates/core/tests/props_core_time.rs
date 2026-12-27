
use std::panic::{catch_unwind, AssertUnwindSafe};
use yunxin_core::query::{clip_visible_source_span, clip_visible_span, moment_ext};
use yunxin_core::speed::{cut_curve, curve_speed_at, local_of, normalize_curve, src_offset, timeline_len, CURVE_MAX, CURVE_MIN, SPEED_MAX, SPEED_MIN};
use yunxin_core::*;


#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo + self.below((hi - lo) as u64 + 1) as i64
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<T: Clone>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize].clone()
    }
    fn log(&mut self, lo: f64, hi: f64) -> f64 {
        (lo.ln() + (hi.ln() - lo.ln()) * self.unit()).exp().clamp(lo, hi)
    }
}

fn cases(name: &str, base: u64, n: u64, mut f: impl FnMut(&mut Rng, u64)) {
    for i in 0..n {
        let seed = base.wrapping_add(i);
        let mut r = Rng::new(seed);
        if let Err(e) = catch_unwind(AssertUnwindSafe(|| f(&mut r, seed))) {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            panic!("{name}：种子 {seed} 挂了：{msg}");
        }
    }
}


const FPS: Fps = Fps::new(30, 1);
const DISSOLVE: Us = 500_000;

const PRESETS: [&[[f64; 2]]; 6] = [
    &[[0.0, 4.0], [0.25, 0.6], [0.75, 0.6], [1.0, 4.0]],
    &[[0.0, 0.6], [0.18, 0.6], [0.32, 4.0], [0.46, 4.0], [0.58, 0.5], [0.7, 0.5], [0.82, 3.0], [1.0, 3.0]],
    &[[0.0, 1.0], [0.2, 5.0], [0.36, 5.0], [0.46, 0.4], [0.62, 0.4], [0.72, 5.0], [0.86, 5.0], [1.0, 1.0]],
    &[[0.0, 10.0], [0.25, 0.1], [0.75, 0.1], [1.0, 10.0]],
    &[[0.0, 0.1], [0.5, 10.0], [1.0, 0.1]],
    &[[0.0, 1.0], [0.25, 0.1], [1.0, 0.1]],
];

fn curve_v(r: &mut Rng) -> f64 {
    match r.below(10) {
        0 => CURVE_MIN,
        1 => CURVE_MAX,
        2 => 1.0,
        _ => r.log(CURVE_MIN, CURVE_MAX),
    }
}

fn rand_curve(r: &mut Rng) -> Vec<[f64; 2]> {
    let raw: Vec<[f64; 2]> = match r.below(8) {
        0 | 1 => r.pick(&PRESETS).to_vec(),
        2 => {
            let v = r.pick(&[CURVE_MIN, CURVE_MAX, 0.5, 2.0]);
            vec![[0.0, v], [1.0, v]]
        }
        _ => {
            let n = r.range(2, 7) as usize;
            let mut us: Vec<f64> = (0..n - 2).map(|_| r.unit()).collect();
            us.push(0.0);
            us.push(1.0);
            us.sort_by(f64::total_cmp);
            let mut last = curve_v(r);
            us.iter()
                .map(|&u| {
                    if !r.chance(0.3) {
                        last = curve_v(r);
                    }
                    [u, last]
                })
                .collect()
        }
    };
    normalize_curve(&raw).unwrap()
}

fn rand_constant(r: &mut Rng) -> f64 {
    match r.below(6) {
        0 => r.pick(&[0.1, 0.111, 0.25, 0.3, 0.333, 0.5, 0.7, 0.99, 1.0, 1.2, 1.5, 1.75, 2.0, 3.7, 10.0, 100.0]),
        1 => (r.range(100, 100_000) as f64) / 1000.0,
        2 => r.log(SPEED_MIN, 1.0),
        3 => r.log(1.0, SPEED_MAX),
        _ => r.log(SPEED_MIN, SPEED_MAX),
    }
}

fn scene(speed: Speed, src: (Us, Us), dur: Us, reverse: bool, start: Us) -> (Project, Clip) {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = false;
    let mut c1 = Clip::new("c1".into(), Source::Video { path: "a.mp4".into(), duration: Some(dur) }, start, src.0, src.1);
    (c1.speed, c1.reverse) = (speed, reverse);
    let mut c2 = Clip::new("c2".into(), Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) }, c1.end(), 0, 3_000_000);
    c2.transition = Some(Transition { kind: "dissolve".into(), duration: DISSOLVE.min(c1.len()) });
    let c3 = Clip::new("c3".into(), Source::Video { path: "c.mp4".into(), duration: Some(10_000_000) }, c2.end() + 10_000_000, 0, 2_000_000);
    p.tracks[0].clips = vec![c1.clone(), c2, c3];
    (p, c1)
}

fn curve_src_len(r: &mut Rng) -> Us {
    match r.below(6) {
        0 => r.range(2, 40),
        1 => r.range(41, 200_000),
        _ => r.range(200_001, 60_000_000),
    }
}

fn curve_scene(r: &mut Rng) -> (Project, Clip) {
    let curve = rand_curve(r);
    let len = curve_src_len(r);
    let src_in = if r.chance(0.5) { 0 } else { r.range(0, 5_000_000) };
    let start = if r.chance(0.6) { 0 } else { r.range(0, 3_000_000) };
    scene(Speed::Curve(curve), (src_in, src_in + len), src_in + len + r.range(0, 2_000_000), r.chance(0.5), start)
}

fn inner_time(r: &mut Rng, c: &Clip) -> Us {
    let (s, e) = (c.start, c.end());
    match r.below(6) {
        0 => s + r.range(1, 12).min(e - s - 1),
        1 => e - r.range(1, 12).min(e - s - 1),
        2 => FPS.time_of(r.range(FPS.frame_of(s) + 1, FPS.frame_of(e - 1)).max(0)).clamp(s + 1, e - 1),
        _ => r.range(s + 1, e - 1),
    }
}

fn curve_ok(c: &Clip) -> bool {
    let Speed::Curve(p) = &c.speed else { return true };
    p.len() >= 2
        && p[0][0] == 0.0
        && p[p.len() - 1][0] == 1.0
        && p.iter().all(|x| x[0].is_finite() && x[1].is_finite() && (CURVE_MIN..=CURVE_MAX).contains(&x[1]))
        && p.windows(2).all(|w| w[0][0] <= w[1][0])
}

fn src_gap(l: &Clip, r: &Clip) -> Us {
    if l.reverse { r.src_out - l.src_in } else { r.src_in - l.src_out }
}

fn dissolve_kept(why: &str, cs: &[Clip], before: Us) {
    let n = cs.iter().position(|c| c.id.as_str() == "c2").unwrap_or_else(|| panic!("{why}：c2 不见了"));
    let (prev, c2) = (&cs[n - 1], &cs[n]);
    assert_eq!(prev.end(), c2.start, "{why}：c2 前面接缝断了 {} vs {}", prev.end(), c2.start);
    let want = before.min(prev.len()).min(c2.len());
    assert_eq!(c2.transition.as_ref().map(|t| t.duration), Some(want), "{why}：c2 的叠化被删或时长不对");
}

fn gaps(why: &str, cs: &[Clip]) -> Vec<(Us, Us)> {
    let n = cs.iter().position(|c| c.id.as_str() == "c2").unwrap();
    cs[..=n].windows(2).inspect(|w| assert!(w[0].end() <= w[1].start, "{why}：{} 和 {} 重叠了", w[0].id, w[1].id)).filter(|w| w[0].end() < w[1].start).map(|w| (w[0].end(), w[1].start)).collect()
}

fn no_gap(why: &str, cs: &[Clip]) {
    let n = cs.iter().position(|c| c.id.as_str() == "c2").unwrap();
    for w in cs[..=n].windows(2) {
        assert_eq!(w[0].end(), w[1].start, "{why}：{} 结尾 {} 和 {} 开头 {} 之间有缝或重叠", w[0].id, w[0].end(), w[1].id, w[1].start);
    }
}

fn split(p: &Project, at: Us) -> Result<Project> {
    apply(p, &[Op::Split { clip: "c1".into(), at }]).map(|a| a.project)
}

fn t1() -> Id {
    "t1".into()
}

fn img(id: &str, len: Us) -> Clip {
    Clip::new(id.into(), Source::Image { path: "ov.png".into() }, 0, 0, len)
}

fn main_at(p: &Project, t: Us) -> Option<(String, Us)> {
    layers_at(p, t).into_iter().find(|l| l.track == p.tracks[0].id && l.local >= 0 && l.local < l.len).map(|l| (l.clip.to_string(), l.source_time))
}

fn same_picture(why: &str, q: &Project, orig: &Clip, times: &[Us], map: impl Fn(Us) -> Option<Us>, tol: impl Fn(Us) -> Us) {
    for &t in times {
        let Some((id, m)) = main_at(q, t) else { panic!("{why}：{t} 主轨没画面（闪黑）") };
        let Some(t0) = map(t) else { continue };
        if id == "c2" || id == "c3" {
            panic!("{why}：{t} 本该是原片段的画面，放的是 {id}");
        }
        let want = orig.moment_at(t0);
        assert!((m - want).abs() <= tol(t0), "{why}：{t} 放素材 {m}，剪之前这一刻是 {want}（容差 {}）", tol(t0));
    }
}

fn all_hold(claims: Vec<(String, bool)>) {
    let bad: Vec<&str> = claims.iter().filter(|c| !c.1).map(|c| c.0.as_str()).collect();
    assert!(bad.is_empty(), "{} 句里 {} 句不成立：\n{}", claims.len(), bad.len(), bad.join("\n"));
}


#[test]
fn b120_b143_b158_b159_curve_split_anywhere_keeps_length_seam_and_transition() {
    for reverse in [false, true] {
        let (p, c1) = scene(Speed::Curve(normalize_curve(PRESETS[5]).unwrap()), (0, 10_000_000), 10_000_000, reverse, 0);
        assert_eq!(c1.len(), 85_666_564);
        let q = split(&p, 20_000_000).unwrap();
        assert_eq!((q.tracks[0].clips[1].start, q.tracks[0].clips[1].end()), (20_000_000, 85_666_564));
    }
    cases("曲线切开", 0x120_0000, 2000, |r, seed| {
        let (p, c1) = curve_scene(r);
        let total = c1.len();
        if total < 2 || c1.src_len() < 2 {
            return;
        }
        for _ in 0..3 {
            let at = inner_time(r, &c1);
            let why = format!("seed={seed} 曲线 {:?} 素材 {}–{} 倒放 {} 开头 {} 长 {total} 在 {at} 切", c1.speed, c1.src_in, c1.src_out, c1.reverse, c1.start);
            let q = split(&p, at).unwrap_or_else(|e| panic!("{why}：切不开：{e}"));
            let cs = &q.tracks[0].clips;
            let (l, rt) = (&cs[0], &cs[1]);
            assert!(l.len() >= 1 && rt.len() >= 1 && l.src_len() >= 1 && rt.src_len() >= 1, "{why}：切出空段");
            assert_eq!(l.start, c1.start, "{why}");
            assert_eq!(l.end(), rt.start, "{why}：两段之间有缝");
            assert_eq!(rt.end(), c1.end(), "{why}：右段结尾漂了 {}", rt.end() - c1.end());
            assert!((l.end() - at).abs() < 10, "{why}：切点 {} 离 {at} 太远", l.end());
            assert_eq!(src_gap(l, rt), 0, "{why}：两段素材没接上");
            assert_eq!(l.src_len() + rt.src_len(), c1.src_len(), "{why}：素材总量变了");
            assert!(curve_ok(l) && curve_ok(rt), "{why}：切出的曲线不合法 {:?} / {:?}", l.speed, rt.speed);
            dissolve_kept(&why, cs, DISSOLVE.min(c1.len()));
            assert_eq!(cs[3].start, p.tracks[0].clips[2].start, "{why}：远处的 c3 被挪了");
        }
    });
}

#[test]
fn b142_normalize_curve_keeps_end_speeds_and_is_idempotent() {
    let fast_ends = normalize_curve(&[[0.0, 4.0], [0.25, 0.6], [0.75, 0.6], [0.9997, 2.0], [1.0, 4.0]]).unwrap();
    assert_eq!(fast_ends.last(), Some(&[1.0, 4.0]));
    cases("normalize_curve", 0x142_0000, 100_000, |r, seed| {
        let n = r.range(0, 9) as usize;
        let mut pts: Vec<[f64; 2]> = Vec::new();
        for _ in 0..n {
            let u = match r.below(8) {
                0 => r.unit() * 0.0005,
                1 => 1.0 - r.unit() * 0.0005,
                2 => r.pick(&[0.0, 1.0, -0.2, 1.3, f64::NAN, f64::INFINITY]),
                3 => pts.last().map_or(0.5, |p| p[0] + r.unit() * 0.0008),
                _ => r.unit(),
            };
            let v = match r.below(8) {
                0 => r.pick(&[0.0, -1.0, f64::NAN, f64::INFINITY, 0.05, 11.0, 1e9]),
                _ => r.log(0.05, 12.0),
            };
            pts.push([u, v]);
        }
        let why = format!("seed={seed} 输入 {pts:?}");
        let valid: Vec<[f64; 2]> = pts.iter().filter(|p| p[0].is_finite() && p[1].is_finite() && p[1] > 0.0).map(|p| [p[0].clamp(0.0, 1.0), p[1].clamp(CURVE_MIN, CURVE_MAX)]).collect();
        let Ok(out) = normalize_curve(&pts) else {
            assert!(valid.is_empty(), "{why}：有能用的点却报错");
            return;
        };
        assert!(!valid.is_empty(), "{why}：没有能用的点却没报错");
        let c = Clip { speed: Speed::Curve(out.clone()), ..Default::default() };
        assert!(curve_ok(&c), "{why}：结果不合法 {out:?}");
        let mut sorted = valid.clone();
        sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(out[0][1], sorted[0][1], "{why}：起点倍速变了 {out:?}");
        assert_eq!(normalize_curve(&out).unwrap(), out, "{why}：收拾两遍不一样");
        assert!(out.iter().all(|o| valid.iter().any(|v| v[1] == o[1])), "{why}：凭空多出倍速 {out:?}");
        let last = sorted[sorted.len() - 1];
        if sorted.len() < 2 || last[0] - sorted[sorted.len() - 2][0] >= 0.0005 {
            assert_eq!(out[out.len() - 1][1], last[1], "{why}：终点倍速变了 {out:?}");
        }
    });
}

#[test]
fn b142_counterexample_last_point_close_to_previous_loses_tail_speed() {
    let mid = normalize_curve(&[[0.5, 1.0], [0.5003, 5.0]]).unwrap();
    let near_end = normalize_curve(&[[0.0, 1.0], [0.9994, 2.0], [0.9997, 5.0]]).unwrap();
    all_hold(vec![
        (format!("最后一点在中间（0.5003）：终点倍速应是 5，实际 {mid:?}"), mid.last().unwrap()[1] == 5.0),
        (format!("最后一点贴着 1（0.9997）：终点倍速应是 5，实际 {near_end:?}"), near_end.last().unwrap()[1] == 5.0),
    ]);
}

#[test]
fn b142_cut_curve_pins_both_ends_and_keeps_inner_points() {
    cases("cut_curve", 0x142_8000, 20_000, |r, seed| {
        let pts = rand_curve(r);
        let a = if r.chance(0.2) { 0.0 } else { r.unit() * 0.999 };
        let b = if r.chance(0.2) { 1.0 } else { a + (1.0 - a) * r.unit().max(1e-6) };
        if b - a < 1e-6 {
            return;
        }
        let why = format!("seed={seed} 曲线 {pts:?} 截 {a}–{b}");
        let out = cut_curve(&pts, a, b);
        if a <= 0.0 && b >= 1.0 {
            assert_eq!(out, pts, "{why}");
            return;
        }
        let span = b - a;
        assert_eq!(out[0], [0.0, curve_speed_at(&pts, a).clamp(CURVE_MIN, CURVE_MAX)], "{why}：起点");
        assert_eq!(out[out.len() - 1], [1.0, curve_speed_at(&pts, b).clamp(CURVE_MIN, CURVE_MAX)], "{why}：终点");
        assert!(out.windows(2).all(|w| w[0][0] < w[1][0]), "{why}：位置没严格递增 {out:?}");
        for p in &out[1..out.len() - 1] {
            assert_eq!(p[1], curve_speed_at(&pts, a + p[0] * span).clamp(CURVE_MIN, CURVE_MAX), "{why}：中间点倍速不对 {p:?}");
        }
        for p in pts.iter().filter(|p| p[0] > a + 1e-6 * span && p[0] < b - 1e-6 * span) {
            let u = (p[0] - a) / span;
            assert!(out.iter().any(|o| (o[0] - u).abs() < 1e-6), "{why}：原控制点 {p:?} 丢了");
        }
    });
}

fn frame_src_span(orig: &Clip, t0: Us) -> Us {
    let half = FPS.frame_us() / 2;
    (orig.moment_at(t0 + half) - orig.moment_at(t0 - half)).abs()
}


fn half_frame(orig: &Clip, t0: Us) -> Us {
    (frame_src_span(orig, t0) / 2).max(16_667)
}

fn probes(r: &mut Rng, from: Us, to: Us, around: &[Us]) -> Vec<Us> {
    let mut v: Vec<Us> = (0..10).map(|_| r.range(from, to - 1)).collect();
    v.extend(around.iter().flat_map(|&c| [c - 1, c, c + 1, c + FPS.frame_us()]).filter(|&t| t >= from && t < to));
    v
}

#[test]
fn b156_curve_insert_freeze_overwrite_cut_range_anywhere_keep_seams() {
    cases("曲线插入/定格/覆盖/删一段", 0x156_0000, 2500, |r, seed| {
        let (p, c1) = curve_scene(r);
        if c1.len() < 4 || c1.src_len() < 2 {
            return;
        }
        let (end, dis, c3_at) = (c1.end(), DISSOLVE.min(c1.len()), p.tracks[0].clips[2].start);
        let at = inner_time(r, &c1);
        let l = if r.chance(0.3) { r.range(1, 40) } else { r.range(1, 3_000_000) };
        let kind = r.below(5);
        let why = format!("seed={seed} 种类{kind} 曲线 {:?} 素材 {}–{} 倒放 {} 开头 {} 长 {} at={at} l={l}", c1.speed, c1.src_in, c1.src_out, c1.reverse, c1.start, c1.len());
        match kind {
            0 | 1 => {
                let op = if kind == 0 {
                    Op::InsertClip { track: t1(), at, clip: img("ins", l) }
                } else {
                    Op::Freeze { clip: "c1".into(), at, duration: l, id: Some("ins".into()) }
                };
                let q = apply(&p, &[op]).unwrap_or_else(|e| panic!("{why}：做不成：{e}")).project;
                let cs = &q.tracks[0].clips;
                let (lt, ins, rt) = (&cs[0], &cs[1], &cs[2]);
                assert_eq!(ins.id.as_str(), "ins", "{why}");
                assert!((ins.start - at).abs() < 10, "{why}：插在 {} 离 {at} 太远", ins.start);
                assert_eq!(ins.len(), l, "{why}");
                no_gap(&why, cs);
                assert_eq!(rt.end(), end + l, "{why}：右段结尾漂了");
                assert_eq!(src_gap(lt, rt), 0, "{why}：两段素材没接上");
                assert!(curve_ok(lt) && curve_ok(rt), "{why}：曲线不合法");
                dissolve_kept(&why, cs, dis);
                assert_eq!(cs[4].start, c3_at + l, "{why}：c3 没跟着推");
            }
            2 => {
                if at + 1 >= end {
                    return;
                }
                let l = l.min(end - at - 1);
                let q = apply(&p, &[Op::OverwriteClip { track: t1(), at, clip: img("ov", l) }]).unwrap_or_else(|e| panic!("{why}：盖不上：{e}")).project;
                let cs = &q.tracks[0].clips;
                let (lt, ov, rt) = (&cs[0], &cs[1], &cs[2]);
                assert_eq!((lt.start, lt.end()), (c1.start, at), "{why}：左段");
                assert_eq!((ov.start, ov.end()), (at, at + l), "{why}：覆盖片段");
                assert_eq!((rt.start, rt.end()), (at + l, end), "{why}：右段");
                assert!(curve_ok(lt) && curve_ok(rt), "{why}：曲线不合法");
                dissolve_kept(&why, cs, dis);
                assert_eq!(cs[4].start, c3_at, "{why}：c3 被挪了");
            }
            4 => {
                let (a, b) = (r.range(0, c1.start), at.min(end - 1));
                if b <= a {
                    return;
                }
                let q = apply(&p, &[Op::CutRange { start: a, end: b }]).unwrap_or_else(|e| panic!("{why}：删不了 {a}–{b}：{e}")).project;
                let cs = &q.tracks[0].clips;
                let lt = &cs[0];
                assert_eq!((lt.start, lt.end()), (a, end - (b - a)), "{why}：删 {a}–{b} 后剩下的");
                assert!(curve_ok(lt), "{why}：曲线不合法");
                dissolve_kept(&why, cs, dis);
                assert_eq!(cs[2].start, c3_at - (b - a), "{why}：c3 没跟着前移");
            }
            _ => {
                let b = (at + l).min(end - 1);
                if b <= at {
                    return;
                }
                let q = apply(&p, &[Op::CutRange { start: at, end: b }]).unwrap_or_else(|e| panic!("{why}：删不了：{e}")).project;
                let cs = &q.tracks[0].clips;
                let (lt, rt) = (&cs[0], &cs[1]);
                assert_eq!((lt.start, lt.end()), (c1.start, at), "{why}：左段");
                assert_eq!((rt.start, rt.end()), (at, end - (b - at)), "{why}：右段");
                assert!(curve_ok(lt) && curve_ok(rt), "{why}：曲线不合法");
                dissolve_kept(&why, cs, dis);
                assert_eq!(cs[3].start, c3_at - (b - at), "{why}：c3 没跟着前移");
            }
        }
    });
}

#[test]
fn b157_curve_trim_and_extend_keep_the_other_end_and_transition() {
    let frame = FPS.frame_us();
    cases("曲线裁剪拉长", 0x157_0000, 3000, |r, seed| {
        let curve = rand_curve(r);
        let len = r.range(200_000, 40_000_000);
        let room = if r.chance(0.3) { 0 } else { r.range(1, 20_000_000) };
        let src_in = if r.chance(0.5) { room } else { r.range(0, room) };
        let start = r.range(0, 5_000_000);
        let (p, c1) = scene(Speed::Curve(curve), (src_in, src_in + len), src_in + len + room, r.chance(0.5), start);
        let (end, dis) = (c1.end(), DISSOLVE.min(c1.len()));
        if c1.len() < 3 * frame {
            return;
        }
        let kind = r.below(6);
        let why = format!("seed={seed} 种类{kind} 曲线 {:?} 素材 {}–{}（总 {}）倒放 {} 开头 {start} 长 {}", c1.speed, c1.src_in, c1.src_out, src_in + len + room, c1.reverse, c1.len());
        let trim = |edge, to, ripple| apply(&p, &[Op::Trim { clip: "c1".into(), edge, to, ripple }]);
        match kind {
            0 | 1 => {
                let to = r.range(start + 1, end - frame);
                let q = trim(Edge::Start, to, kind == 1).unwrap_or_else(|e| panic!("{why}：裁头到 {to} 失败：{e}")).project;
                let c = &q.tracks[0].clips[0];
                if kind == 0 {
                    assert_eq!((c.start, c.end()), (to, end), "{why}：不波纹裁头到 {to}");
                } else {
                    assert_eq!((c.start, c.end()), (start, end - (to - start)), "{why}：波纹裁头到 {to}");
                }
                assert!(curve_ok(c), "{why}");
                dissolve_kept(&why, &q.tracks[0].clips, dis);
            }
            2 | 3 => {
                let to = r.range(start + frame, end - 1);
                let q = trim(Edge::End, to, kind == 2).unwrap_or_else(|e| panic!("{why}：裁尾到 {to} 失败：{e}")).project;
                let c = &q.tracks[0].clips[0];
                assert_eq!((c.start, c.end()), (start, to), "{why}：裁尾到 {to}");
                assert!(curve_ok(c), "{why}");
                if kind == 2 {
                    dissolve_kept(&why, &q.tracks[0].clips, dis);
                } else {
                    assert_eq!(q.tracks[0].clips[1].start, end, "{why}：不波纹裁尾挪了后面的");
                }
            }
            _ => {
                let head = kind == 4;
                let ext = if r.chance(0.3) { r.range(1, 40) } else { r.range(1, 4_000_000) };
                let (edge, to) = if head { (Edge::Start, start - ext) } else { (Edge::End, end + ext) };
                if to < 0 {
                    return;
                }
                match trim(edge, to, !head) {
                    Ok(a) => {
                        let c = &a.project.tracks[0].clips[0];
                        let want = if head { (to, end) } else { (start, to) };
                        assert_eq!((c.start, c.end()), want, "{why}：拉长到 {to}");
                        assert!(curve_ok(c), "{why}");
                        assert!(c.src_in >= 0 && c.src_out <= src_in + len + room, "{why}：素材越界 {}–{}", c.src_in, c.src_out);
                        dissolve_kept(&why, &a.project.tracks[0].clips, dis);
                    }
                    Err(e) => {
                        let low = head != c1.reverse;
                        let have = if low { c1.src_in } else { src_in + len + room - c1.src_out };
                        assert!(e.message.contains("素材不够") || e.message.contains("超出合法范围"), "{why}：拉长 {ext} 报了别的错：{e}");
                        let need = (ext as f64 * c1.src_len() as f64 / c1.len() as f64).ceil() as Us;
                        assert!(have < 2 * need + 10, "{why}：素材余量 {have} 够拉 {ext}（约要 {need}），却报 {e}");
                    }
                }
            }
        }
    });
}

fn parse_fmt(s: &str) -> Option<Us> {
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |x| (true, x));
    let s = s.strip_suffix('s').unwrap_or(s);
    let (m, rest) = s.split_once(':').map_or((0i64, s), |(m, r)| (m.parse().unwrap_or(-1), r));
    let (sec, cs) = rest.split_once('.')?;
    let v = ((m * 60 + sec.parse::<i64>().ok()?) * 100 + cs.parse::<i64>().ok()?) * 10_000;
    (m >= 0).then_some(if neg { -v } else { v })
}

#[test]
fn b160_extend_past_footage_says_not_enough_with_an_honest_nonnegative_max() {
    let (p, _) = scene(Speed::Curve(vec![[0.0, 0.1], [1.0, 0.1]]), (0, 1_000_000_000), 2_000_003_333, false, 0);
    let e = apply(&p, &[Op::Trim { clip: "c1".into(), edge: Edge::End, to: 20_000_033_334, ripple: true }]).unwrap_err();
    assert!(e.message.contains("素材不够") && !e.message.contains('-'), "{e}");
    cases("拉长素材不够", 0x160_0000, 3000, |r, seed| {
        let speed = if r.chance(0.6) { Speed::Curve(rand_curve(r)) } else { Speed::Constant(rand_constant(r)) };
        let len = match r.below(3) {
            0 => r.range(100_000, 10_000_000),
            1 => r.range(10_000_000, 1_000_000_000),
            _ => r.range(1_000_000_000, 400_000_000_000),
        };
        let room = if r.chance(0.3) { 0 } else { r.range(0, len / 4) };
        let reverse = r.chance(0.5);
        let head = r.chance(0.5);
        let low = head != reverse;
        let src_in = if low { room } else { 0 };
        let dur = src_in + len + if low { 0 } else { room };
        let (p, c1) = scene(speed, (src_in, src_in + len), dur, reverse, 0);
        if c1.len() < 2 {
            return;
        }
        let avg = c1.len() as f64 / c1.src_len() as f64;
        let over = ((room as f64 + 1.0 + r.unit() * len as f64 * r.pick(&[0.001, 1.0, 1000.0])) * avg).ceil().min(1e15) as Us;
        let start = if head { over + r.range(0, 1_000_000) } else { 0 };
        let (mut p, mut c1) = (p, c1);
        if head {
            p.tracks[0].clips[0].start = start;
            p.tracks[0].clips[1].start = start + c1.len();
            p.tracks[0].clips[2].start = start + c1.len() + 10_000_000 + 3_000_000;
            c1.start = start;
        }
        let (edge, to) = if head { (Edge::Start, c1.start - over) } else { (Edge::End, c1.end() + over) };
        let why = format!("seed={seed} {:?} 素材 {}–{}（总 {dur}）倒放 {reverse} 拉{} {over}", c1.speed, c1.src_in, c1.src_out, if head { "头" } else { "尾" });
        let res = catch_unwind(|| apply(&p, &[Op::Trim { clip: "c1".into(), edge, to, ripple: true }]));
        let res = res.unwrap_or_else(|_| panic!("{why}：崩了"));
        let Err(e) = res else { panic!("{why}：素材不够却拉成了") };
        assert!(e.message.contains("素材不够"), "{why}：报的不是素材不够：{e}");
        let max = e.message.split("最多还能拉 ").nth(1).and_then(parse_fmt).unwrap_or_else(|| panic!("{why}：读不出最多还能拉多少：{e}"));
        assert!(max >= 0 && !e.message.contains('-'), "{why}：最多还能拉是负的：{e}");
        if max > 20_000 {
            let less = max - 10_000;
            let (edge, to) = if head { (Edge::Start, c1.start - less) } else { (Edge::End, c1.end() + less) };
            if let Err(e2) = apply(&p, &[Op::Trim { clip: "c1".into(), edge, to, ripple: true }]) {
                assert!(!e2.message.contains("素材不够"), "{why}：说最多还能拉 {max}，拉 {less} 却又说素材不够：{e2}");
            }
        }
    });
}

#[test]
fn b161_garbage_curves_fail_cleanly_and_never_survive_an_edit() {
    cases("坏曲线", 0x161_0000, 3000, |r, seed| {
        let n = r.pick(&[0usize, 1, 2, 3, 5, 9, 100]);
        let pts: Vec<[f64; 2]> = (0..n)
            .map(|_| {
                let u = match r.below(5) {
                    0 => r.pick(&[f64::NAN, f64::INFINITY, -1.0, 2.0, -0.0, 1.0, 0.0]),
                    _ => r.unit(),
                };
                let v = match r.below(4) {
                    0 => r.pick(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -2.0, 0.0, 1e-9, 0.099, 10.01, 1e300]),
                    _ => r.log(CURVE_MIN, CURVE_MAX),
                };
                [u, v]
            })
            .collect();
        let mut pts = pts;
        if pts.len() >= 2 && r.chance(0.6) {
            let last = pts.len() - 1;
            (pts[0][0], pts[last][0]) = (0.0, 1.0);
        }
        let why = format!("seed={seed} 点 {pts:?}");
        let (p, c1) = scene(Speed::Constant(1.0), (0, r.range(2, 20_000_000)), 30_000_000, r.chance(0.5), 0);
        let usable = pts.iter().any(|p| p[0].is_finite() && p[1].is_finite() && p[1] > 0.0);
        let got = catch_unwind(|| apply(&p, &[Op::SetSpeed { clip: "c1".into(), speed: Speed::Curve(pts.clone()), ripple: true }])).unwrap_or_else(|_| panic!("{why}：set_speed 崩了"));
        match got {
            Ok(a) => {
                assert!(usable, "{why}：没有能用的点却收下了");
                let c = &a.project.tracks[0].clips[0];
                assert!(curve_ok(c) && c.len() >= 1, "{why}：收下的曲线不合法 {:?}", c.speed);
            }
            Err(e) => assert!(!usable || e.message.contains("太短"), "{why}：有能用的点却报错：{e}"),
        }
        let mut raw = c1.clone();
        raw.speed = Speed::Curve(pts.clone());
        let mut fresh = Project::new(1080, 1920, FPS);
        fresh.settings.magnet = false;
        let added = apply(&fresh, &[Op::AddClip { track: t1(), clip: raw.clone() }]);
        assert_eq!(added.is_ok(), curve_ok(&raw) && raw.len() >= 1, "{why}：add_clip 收不收跟曲线合不合法对不上：{:?}", added.err());
        if curve_ok(&raw) || pts.iter().any(|p| !(p[1].is_finite() && p[1] > 0.0)) || pts.is_empty() {
            return;
        }
        let mut dirty = p.clone();
        dirty.tracks[0].clips[0].speed = Speed::Curve(pts.clone());
        let at = r.range(1, 1_000_000);
        for op in [
            Op::Split { clip: "c1".into(), at },
            Op::Trim { clip: "c1".into(), edge: Edge::Start, to: at, ripple: false },
            Op::Trim { clip: "c1".into(), edge: Edge::End, to: at + 40_000, ripple: true },
            Op::InsertClip { track: t1(), at, clip: img("x", 100_000) },
            Op::Freeze { clip: "c1".into(), at, duration: 100_000, id: None },
            Op::OverwriteClip { track: t1(), at, clip: img("x", 100_000) },
            Op::CutRange { start: at, end: at + 10_000 },
            Op::Reverse { clip: "c1".into() },
        ] {
            let res = catch_unwind(|| apply(&dirty, &[op.clone()])).unwrap_or_else(|_| panic!("{why}：脏草稿上 {op:?} 崩了"));
            if let Ok(a) = res {
                assert!(a.project.tracks.iter().flat_map(|t| &t.clips).all(curve_ok), "{why}：{op:?} 成功了但坏曲线还在");
            }
        }
    });
}

#[test]
fn b161_counterexample_dirty_curve_with_negative_speed_crashes_insert() {
    let (mut p, _) = scene(Speed::Constant(1.0), (0, 1_000_000), 2_000_000, false, 0);
    p.tracks[0].clips[0].speed = Speed::Curve(vec![[0.0, -2.0]]);
    let r = catch_unwind(|| apply(&p, &[Op::InsertClip { track: t1(), at: 500, clip: img("x", 100_000) }]).is_err());
    assert_eq!(r.ok(), Some(true), "应当干净地报错，实际崩了");
}

fn preset_scene(r: &mut Rng) -> (Project, Clip) {
    let curve = normalize_curve(r.pick(&PRESETS)).unwrap();
    let len = r.range(1_000_000, 60_000_000);
    let src_in = if r.chance(0.5) { 0 } else { r.range(0, 3_000_000) };
    scene(Speed::Curve(curve), (src_in, src_in + len), src_in + len + 1_000_000, r.chance(0.5), 0)
}

#[test]
fn b162_curve_edits_keep_every_remaining_moment_and_have_no_threshold_jump() {
    let frame = FPS.frame_us();
    cases("曲线剪完画面不漂", 0x162_0000, 1000, |r, seed| {
        let (p, c1) = preset_scene(r);
        let (s, e) = (c1.start, c1.end());
        let to = r.range(s + 1, e - frame - 1);
        let kind = r.below(4);
        let why = format!("seed={seed} 种类{kind} 曲线 {:?} 素材 {}–{} 倒放 {} 长 {} to={to}", c1.speed, c1.src_in, c1.src_out, c1.reverse, c1.len());
        let run = |to: Us| -> Project {
            let op = match kind {
                0 => Op::Trim { clip: "c1".into(), edge: Edge::Start, to, ripple: false },
                1 => Op::Trim { clip: "c1".into(), edge: Edge::End, to: to + frame, ripple: true },
                2 => Op::Split { clip: "c1".into(), at: to },
                _ => Op::CutRange { start: to, end: (to + 700_000).min(e - 1) },
            };
            apply(&p, &[op]).unwrap_or_else(|err| panic!("{why}：做不成：{err}")).project
        };
        let cut_end = (to + 700_000).min(e - 1);
        let map = |t: Us| -> Option<Us> {
            match kind {
                0 if t < to => None,
                1 if t >= to + frame => None,
                3 if t >= to => Some(t + (cut_end - to)).filter(|&t0| t0 < e),
                _ => Some(t),
            }
        };
        let q = run(to);
        let times = probes(r, s, e, &[to]);
        same_picture(&why, &q, &c1, &times.iter().copied().filter(|&t| map(t).is_some() && (kind != 1 || t < to + frame)).collect::<Vec<_>>(), map, |t0| half_frame(&c1, t0));
        let q2 = run(to + 1);
        for &t in times.iter().filter(|&&t| t > to + 1 && t < to + frame - 1 || t > to + 700_002 && t < e - 1) {
            if let (Some((a, ma)), Some((b, mb))) = (main_at(&q, t), main_at(&q2, t)) {
                if a == b && a != "c2" && map(t).is_some() && kind != 3 {
                    assert!((ma - mb).abs() <= half_frame(&c1, t) / 4, "{why}：to 挪 1 微秒，{t} 的画面从 {ma} 跳到 {mb}");
                }
            }
        }
    });
}

#[test]
fn b162_counterexample_trim_head_shifts_slow_part_by_several_frames() {
    let curve = normalize_curve(&[[0.0, 0.1], [0.2857627111004042, 0.6507305160356053], [0.4730562306292156, 1.263611750332643], [0.7517543450488205, 0.1], [1.0, 0.1]]).unwrap();
    let (p, c1) = scene(Speed::Curve(curve), (0, 40_063_825), 41_063_825, false, 0);
    let q = apply(&p, &[Op::Trim { clip: "c1".into(), edge: Edge::Start, to: 8_247_375, ripple: false }]).unwrap().project;
    let t = 62_795_836;
    let (want, got) = (c1.moment_at(t), q.tracks[0].clips[0].moment_at(t));
    assert!((got - want).abs() <= half_frame(&c1, t), "第 {t} 微秒剪前放素材 {want}，剪后放 {got}，差 {}（容差 {}）", (got - want).abs(), half_frame(&c1, t));
}

fn const_scene(r: &mut Rng) -> (Project, Clip) {
    let s = rand_constant(r);
    let k = (s / 2.0).max(1.0);
    let len = (r.range(150_000, 10_000_000) as f64 * k) as Us;
    let src_in = if r.chance(0.4) { 0 } else { r.range(0, 3_000_000) };
    let start = if r.chance(0.6) { 0 } else { r.range(0, 3_000_000) };
    scene(Speed::Constant(s), (src_in, src_in + len), src_in + len + r.range(0, 2_000_000), r.chance(0.5), start)
}

fn grain(c: &Clip) -> Us {
    match c.speed {
        Speed::Constant(s) if s < 1.0 => (1.0 / s).ceil() as Us,
        _ => 1,
    }
}

fn const_tol(c: &Clip) -> Us {
    match c.speed {
        Speed::Constant(s) => s.ceil() as Us + 1,
        _ => unreachable!(),
    }
}

#[test]
fn b191_constant_speed_edits_at_any_microsecond_keep_seams_transition_and_picture() {
    cases("常速剪", 0x191_0000, 15_000, |r, seed| {
        let (p, c1) = const_scene(r);
        let (s, e) = (c1.start, c1.end());
        if e - s < 4 {
            return;
        }
        let Speed::Constant(speed) = c1.speed else { unreachable!() };
        let (g, dis, c3_at) = (grain(&c1), DISSOLVE.min(c1.len()), p.tracks[0].clips[2].start);
        let at = inner_time(r, &c1);
        if at - s < 8 * g || e - at < 8 * g {
            return;
        }
        let kind = r.below(5);
        let why = format!("seed={seed} 种类{kind} {speed}x 素材 {}–{} 倒放 {} 开头 {s} 长 {} at={at}", c1.src_in, c1.src_out, c1.reverse, c1.len());
        match kind {
            0 => {
                let q = split(&p, at).unwrap_or_else(|err| panic!("{why}：切不开：{err}"));
                let cs = &q.tracks[0].clips;
                let (l, rt) = (&cs[0], &cs[1]);
                if speed >= 1.0 {
                    assert_eq!(l.end(), at, "{why}：快放切点偏了");
                } else {
                    assert!(l.end() <= at && at - l.end() < FPS.frame_us() / 2, "{why}：慢放切点 {} 偏了", l.end());
                }
                assert_eq!(rt.end(), e, "{why}：右段结尾挪了");
                assert!(src_gap(l, rt).abs() <= (1.5 * speed).ceil() as Us, "{why}：两段素材错开 {}", src_gap(l, rt));
                no_gap(&why, cs);
                dissolve_kept(&why, cs, dis);
                same_picture(&why, &q, &c1, &probes(r, s, e, &[at]), Some, |_| const_tol(&c1));
            }
            1 => {
                let b = r.range(at + 1, (at + 200_000).min(e - 2 * g)).max(at + 1);
                let q = apply(&p, &[Op::OverwriteClip { track: t1(), at, clip: img("ov", b - at) }]).unwrap_or_else(|err| panic!("{why}：盖不上：{err}")).project;
                let cs = &q.tracks[0].clips;
                let ov = cs.iter().find(|c| c.id.as_str() == "ov").unwrap();
                assert_eq!(ov.start, at, "{why}");
                assert!(ov.end() <= b && b - ov.end() < g, "{why}：覆盖片段让得太多：结尾 {}（要 {b}）", ov.end());
                assert_eq!(cs[cs.len() - 3].end(), e, "{why}：被覆盖的片段结尾挪了");
                let gs = gaps(&format!("{why} 覆盖到 {b}"), cs);
                assert!(gs.iter().all(|&(x, y)| y - x < g), "{why}：缝太大 {gs:?}");
                dissolve_kept(&why, cs, dis);
                let ts: Vec<Us> = probes(r, s, e, &[at, b]).into_iter().filter(|&t| !gs.iter().any(|&(x, y)| t >= x && t < y)).collect();
                same_picture(&why, &q, &c1, &ts, |t| Some(t).filter(|&t| t < at || t >= b), |_| const_tol(&c1));
            }
            2 => {
                let b = r.range(at + 1, (at + 200_000).min(e - 2 * g)).max(at + 1);
                let q = apply(&p, &[Op::CutRange { start: at, end: b }]).unwrap_or_else(|err| panic!("{why}：删不了：{err}")).project;
                let cs = &q.tracks[0].clips;
                let gs = gaps(&format!("{why} 删到 {b}"), cs);
                assert!(gs.iter().all(|&(x, y)| y - x < g), "{why}：缝太大 {gs:?}");
                dissolve_kept(&why, cs, dis);
                assert_eq!(cs[cs.len() - 3].end(), e - (b - at), "{why}：后段没整体前移");
                assert_eq!(cs[cs.len() - 1].start, c3_at - (b - at), "{why}：c3 没跟着前移");
                let ts: Vec<Us> = probes(r, s, e - (b - at), &[at]).into_iter().filter(|&t| !gs.iter().any(|&(x, y)| t >= x && t < y) && !(t >= at - g && t < at)).collect();
                same_picture(&why, &q, &c1, &ts, |t| Some(if t < at { t } else { t + (b - at) }), |_| const_tol(&c1));
            }
            3 => {
                if at > e - FPS.frame_us() {
                    return;
                }
                let q = apply(&p, &[Op::Trim { clip: "c1".into(), edge: Edge::Start, to: at, ripple: false }]).unwrap_or_else(|err| panic!("{why}：裁头失败：{err}")).project;
                let c = &q.tracks[0].clips[0];
                assert!(c.start <= at && at - c.start < g && c.end() == e, "{why}：裁头后 {}–{}", c.start, c.end());
                dissolve_kept(&why, &q.tracks[0].clips, dis);
                same_picture(&why, &q, &c1, &probes(r, at, e, &[at]), Some, |_| const_tol(&c1));
            }
            _ => {
                if at < s + FPS.frame_us() {
                    return;
                }
                let q = apply(&p, &[Op::Trim { clip: "c1".into(), edge: Edge::End, to: at, ripple: true }]).unwrap_or_else(|err| panic!("{why}：裁尾失败：{err}")).project;
                let c = &q.tracks[0].clips[0];
                assert!(c.start == s && c.end() <= at && at - c.end() < g, "{why}：裁尾后 {}–{}", c.start, c.end());
                dissolve_kept(&why, &q.tracks[0].clips, dis);
                same_picture(&why, &q, &c1, &probes(r, s, c.end(), &[at]), Some, |_| const_tol(&c1));
            }
        }
    });
}


#[test]
fn b191_counterexample_cut_or_overwrite_just_after_slow_clip_head_fails() {
    let (p, _) = scene(Speed::Constant(0.1), (0, 1_000_000), 2_000_000, false, 0);
    let cut = apply(&p, &[Op::CutRange { start: 1, end: 2 }]);
    let ov = apply(&p, &[Op::OverwriteClip { track: t1(), at: 1, clip: img("ov", 50_000) }]);
    let (p2, _) = scene(Speed::Constant(0.2060064238040031), (2_061_874, 2_262_135), 3_262_135, true, 1_358_411);
    let cut_at = split(&p2, 1_358_421).unwrap().tracks[0].clips[0].end();
    let (mut head, mut tail) = (Vec::new(), Vec::new());
    for s in [0.1, 0.25, 0.3] {
        let (p, c1) = scene(Speed::Constant(s), (0, 1_000_000), 2_000_000, false, 0);
        for k in 1..=30 {
            for (side, at) in [(&mut head, k), (&mut tail, c1.end() - k - 2)] {
                if apply(&p, &[Op::CutRange { start: at, end: at + 2 }]).is_err() {
                    side.push(format!("{s}x 删@{k}"));
                }
                if apply(&p, &[Op::OverwriteClip { track: t1(), at, clip: img("ov", 2) }]).is_err() {
                    side.push(format!("{s}x 盖@{k}"));
                }
            }
        }
    }
    all_hold(vec![
        (format!("0.1 倍片段删 [1, 2) 微秒该做得成：{:?}", cut.as_ref().err()), cut.is_ok()),
        (format!("0.1 倍片段在 1 微秒处覆盖该做得成：{:?}", ov.as_ref().err()), ov.is_ok()),
        (format!("0.206 倍片段开头后 10 微秒（1358421）切开，切点不该晚于它，实际落在 {cut_at}"), cut_at <= 1_358_421),
        (format!("离开头 1–30 微秒处删 / 覆盖 2 微秒（180 种）都该做得成，{} 种报错：{}", head.len(), head.join("、")), head.is_empty()),
        (format!("离结尾 1–30 微秒处删 / 覆盖 2 微秒（180 种）都该做得成，{} 种报错：{}", tail.len(), tail.join("、")), tail.is_empty()),
    ]);
}


#[test]
fn b191_counterexample_speed_near_one_over_k_split_drifts_and_drops_transition() {
    let (p, c1) = scene(Speed::Constant(0.49999), (0, 6_459_679), 6_459_689, false, 0);
    let q = split(&p, 5_187_170).unwrap();
    let cs = &q.tracks[0].clips;
    let fixed = (format!("0.49999 倍在 5187170 切开：右段结尾该一微秒不差，实际漂了 {} 微秒", cs[1].end() - c1.end()), cs[1].end() == c1.end());
    let (mut n, mut long, mut short, mut dropped, mut late, mut c2_moved) = (0, 0, 0, 0, 0, 0);
    let mut first = String::new();
    for (k, s) in [0.49999, 0.3333333, 0.2499999, 0.1000001, 0.5000001, 0.3333333432674408].into_iter().enumerate() {
        let mut r = Rng::new(0x191_7000 + k as u64);
        for _ in 0..400 {
            let len = r.range(1_000_000, 8_000_000);
            let (p, c1) = scene(Speed::Constant(s), (0, len), len + 10, r.chance(0.5), 0);
            let at = r.range(100, c1.len() - 100);
            let q = split(&p, at).unwrap();
            let cs = &q.tracks[0].clips;
            n += 1;
            let d = cs[1].end() - c1.end();
            long += usize::from(d > 0);
            short += usize::from(d < 0);
            late += usize::from(cs[0].end() > at);
            c2_moved += usize::from(cs[2].start != c1.end());
            if cs[2].transition.is_none() {
                dropped += 1;
                if first.is_empty() {
                    first = format!("头一个：{s}x 素材长 {len} 倒放 {} 在 {at} 切，右段结尾漂 {d}", c1.reverse);
                }
            }
        }
    }
    all_hold(vec![
        fixed,
        (format!("{n} 次切开，右段结尾都该一微秒不差，实际漂了 {} 次（长了 {long} 次、短了 {short} 次），后面的 c2 被挪动 {c2_moved} 次", long + short), long + short == 0),
        (format!("{n} 次切开，后面 c2 的叠化都该还在，实际被删 {dropped} 次。{first}"), dropped == 0),
        (format!("{n} 次切开，切点都不该晚于要的那一刻，实际晚了 {late} 次"), late == 0),
    ]);
}

#[test]
fn b191_counterexample_slow_cut_range_leaves_gap_and_black_frame() {
    let (p, _) = scene(Speed::Constant(0.111), (0, 2_000_000), 3_000_000, false, 18_819);
    let q = apply(&p, &[Op::CutRange { start: 2_533_340, end: 3_106_716 }]).unwrap().project;
    let cs = &q.tracks[0].clips;
    let t = FPS.time_of(76);
    let black = (format!("第 76 帧（{t} 微秒）主轨该有画面：左段到 {}，后段从 {} 开始", cs[0].end(), cs[1].start), main_at(&q, t).is_some());
    let (mut m, _) = scene(Speed::Constant(0.111), (0, 2_000_000), 3_000_000, false, 0);
    m.settings.magnet = true;
    m.tracks[0].clips.truncate(2);
    let q = apply(&m, &[Op::CutRange { start: 2_514_521, end: 3_087_897 }]).unwrap().project;
    let cs = &q.tracks[0].clips;
    all_hold(vec![black, (format!("磁吸主轨删一段后该首尾相接：左段到 {}，后段从 {} 开始", cs[0].end(), cs[1].start), cs[0].end() == cs[1].start)]);
}


fn fps_table() -> Vec<Fps> {
    let mut v: Vec<Fps> = (1..=240).map(|n| Fps::new(n, 1)).collect();
    v.extend([24, 30, 48, 60, 120, 240].map(|n| Fps::new(n * 1000, 1001)));
    v.extend([Fps::new(7, 3), Fps::new(1_000_000, 1), Fps::new(999_999, 7), Fps::new(25, 2)]);
    v
}

#[test]
fn time_frame_round_trip_exhaustive() {
    let common = [Fps::new(24, 1), Fps::new(25, 1), Fps::new(30, 1), Fps::new(50, 1), Fps::new(60, 1), Fps::new(24000, 1001), Fps::new(30000, 1001), Fps::new(60000, 1001), Fps::new(120, 1)];
    let mut checked = 0u64;
    for f in fps_table() {
        let exact = 1e6 * f.den as f64 / f.num as f64;
        assert!((f.frame_us() as f64 - exact).abs() <= 0.5 + 1e-9, "{f:?} frame_us {}", f.frame_us());
        let top = if common.contains(&f) { (3600.0 * f.as_f64()).ceil() as i64 } else { 20_000 };
        let mut prev = f.time_of(-1001);
        for n in -1000..=top {
            let t = f.time_of(n);
            assert_eq!(f.frame_of(t), n, "{f:?} 第 {n} 帧 time_of={t}");
            assert_eq!(f.frame_of(t - 1), n - 1, "{f:?} 第 {n} 帧不是最早的那一微秒");
            assert!(t > prev, "{f:?} 第 {n} 帧时间没变晚");
            prev = t;
            checked += 1;
        }
    }
    assert!(checked > 5_000_000);
}

#[test]
fn time_frame_round_trip_random_rates() {
    cases("帧换算", 0x7100_0000, 200_000, |r, seed| {
        let any_den = r.range(1, 1001) as u32;
        let f = Fps::new(r.range(1, 1_000_000) as u32, r.pick(&[1u32, 1, 2, 3, 7, 1001, any_den]));
        if f.as_f64() > 1_000_000.0 {
            return;
        }
        let n = match r.below(3) {
            0 => r.range(-1_000_000_000, 1_000_000_000),
            1 => r.range(-100, 100),
            _ => r.range(0, 10_000_000),
        };
        let t = f.time_of(n);
        assert_eq!(f.frame_of(t), n, "seed={seed} {f:?} n={n}");
        assert_eq!(f.frame_of(t - 1), n - 1, "seed={seed} {f:?} n={n}");
        assert!(f.time_of(n + 1) > t, "seed={seed} {f:?} n={n}");
    });
}

#[test]
fn time_frame_counterexample_rates_above_a_million_or_zero_den() {
    let f = Fps::new(2_000_000, 1);
    let z = Fps::new(30, 0);
    all_hold(vec![
        (format!("2000000 帧/秒：frame_of(time_of(1)) 该是 1，time_of(1)={} frame_of={}", f.time_of(1), f.frame_of(f.time_of(1))), f.frame_of(f.time_of(1)) == 1),
        (format!("分母 0：frame_of(time_of(5)) 该是 5，time_of(5)={} frame_of={}", z.time_of(5), z.frame_of(z.time_of(5))), z.frame_of(z.time_of(5)) == 5),
    ]);
}

#[test]
fn seconds_and_fmt_time_round_trip() {
    for t in [0, 1, -1, 4_999, 5_000, -5_000, 59_995_000, 3_599_995_000, i64::MAX, i64::MIN, (1 << 50) - 1, -(1 << 50) + 1] {
        let _ = fmt_time(t);
    }
    let back = |s: &str| -> i128 {
        let (neg, s) = s.strip_prefix('-').map_or((false, s), |x| (true, x));
        let s = s.strip_suffix('s').unwrap_or(s);
        let (m, rest) = s.split_once(':').map_or((0i128, s), |(m, r)| (m.parse().unwrap(), r));
        let (sec, cs) = rest.split_once('.').unwrap();
        let sec: i128 = sec.parse().unwrap();
        assert!(sec < 60 || m == 0 && !s.contains(':'), "秒位 {sec} 越过 60：{s}");
        let v = ((m * 60 + sec) * 100 + cs.parse::<i128>().unwrap()) * 10_000;
        if neg { -v } else { v }
    };
    let mut prev = (0i64, 0i128);
    cases("秒和显示", 0x7200_0000, 300_000, |r, seed| {
        let t = match r.below(4) {
            0 => r.range(-(1 << 50) + 1, (1 << 50) - 1),
            1 => r.range(-100_000_000, 100_000_000),
            2 => r.range(-10_000, 10_000),
            _ => (r.next() >> 1) as i64 * if r.chance(0.5) { -1 } else { 1 },
        };
        if t.unsigned_abs() < 1 << 50 {
            assert_eq!(secs(to_secs(t)), t, "seed={seed} t={t}");
        }
        let s = fmt_time(t);
        let want = (t.unsigned_abs() as i128 + 5_000) / 10_000 * 10_000 * t.signum() as i128;
        assert_eq!(back(&s), want, "seed={seed} t={t} 显示 {s}");
        if t >= 0 && prev.0 >= 0 && t >= prev.0 {
            assert!(back(&s) >= prev.1, "seed={seed} {t} 显示得比 {} 还小", prev.0);
        }
        prev = (t, back(&s));
    });
}

#[test]
fn curve_speed_at_stays_between_control_speeds() {
    cases("曲线取值", 0x7300_0000, 20_000, |r, seed| {
        let pts = rand_curve(r);
        let lo = pts.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        let hi = pts.iter().map(|p| p[1]).fold(0.0, f64::max);
        for _ in 0..8 {
            let u = r.unit() * 1.4 - 0.2;
            let v = curve_speed_at(&pts, u);
            assert!(v >= lo * (1.0 - 1e-12) && v <= hi * (1.0 + 1e-12), "seed={seed} {pts:?} u={u} 倍速 {v} 不在 {lo}–{hi}");
        }
        for (k, p) in pts.iter().enumerate() {
            if k > 0 && pts[k - 1][0] == p[0] {
                continue;
            }
            let v = curve_speed_at(&pts, p[0]);
            assert!((v - p[1]).abs() <= 1e-12 * p[1], "seed={seed} {pts:?} 控制点 {p:?} 上取到 {v}");
        }
    });
}

#[test]
fn curve_mapping_matches_a_slow_reference_bit_for_bit() {
    fn reference(pts: &[[f64; 2]], src: Us) -> Vec<(f64, f64)> {
        let step = src as f64 / 240.0;
        let mut out = vec![(0.0, 0.0)];
        let mut y = 0.0;
        for i in 0..240 {
            y += step / curve_speed_at(pts, (i as f64 + 0.5) / 240.0);
            out.push(((i + 1) as f64 * step, y));
        }
        out
    }
    fn look(k: &[(f64, f64)], from: usize, v: f64) -> f64 {
        let col = |p: &(f64, f64), c: usize| if c == 0 { p.0 } else { p.1 };
        let i = k.partition_point(|p| col(p, from) <= v).clamp(1, k.len() - 1);
        let (a, b) = (&k[i - 1], &k[i]);
        let x = ((v - col(a, from)) / (col(b, from) - col(a, from)).max(1e-12)).clamp(0.0, 1.0);
        col(a, 1 - from) + (col(b, 1 - from) - col(a, 1 - from)) * x
    }
    cases("曲线对拍", 0x7400_0000, 3000, |r, seed| {
        let pts = rand_curve(r);
        let src = curve_src_len(r);
        let k = reference(&pts, src);
        let sp = Speed::Curve(pts.clone());
        let len = timeline_len(&sp, src);
        assert_eq!(len, k[240].1.round() as Us, "seed={seed} {pts:?} src={src}");
        for _ in 0..10 {
            let local = r.range(-5, len + 5);
            assert_eq!(src_offset(&sp, src, local), look(&k, 1, local as f64).round() as Us, "seed={seed} {pts:?} src={src} local={local}");
            let off = r.range(-5, src + 5);
            assert_eq!(local_of(&sp, src, off), look(&k, 0, off as f64).round() as Us, "seed={seed} {pts:?} src={src} off={off}");
        }
    });
}

#[test]
fn clip_length_is_monotone_and_mappings_round_trip_within_rounding() {
    let speeds = [0.1, 0.111, 0.25, 0.3, 0.333, 0.5, 0.7, 0.99, 1.0, 1.2, 1.5, 1.75, 2.0, 3.7, 10.0, 100.0];
    for &s in &speeds {
        let sp = Speed::Constant(s);
        let mut prev = 0;
        for src in 0..=20_000 {
            let l = timeline_len(&sp, src);
            assert!(l >= prev, "{s}x 素材 {src} 长 {l} 比 {} 短", prev);
            assert!((l as f64 - src as f64 / s).abs() <= 0.5 + 1e-6, "{s}x 素材 {src} 长 {l}，精确值 {}，不是四舍五入", src as f64 / s);
            assert_eq!(l, local_of(&sp, src, src), "{s}x 素材 {src}：timeline_len 和 local_of 对不上");
            prev = l;
        }
    }
    cases("长度与换算", 0x7500_0000, 40_000, |r, seed| {
        let curve = r.chance(0.3);
        let sp = if curve { Speed::Curve(rand_curve(r)) } else { Speed::Constant(rand_constant(r)) };
        let (a, b) = (curve_src_len(r), curve_src_len(r));
        let (a, b) = (a.min(b), a.max(b));
        assert!(timeline_len(&sp, a) <= timeline_len(&sp, b), "seed={seed} {sp:?} {a} {b}");
        let len = timeline_len(&sp, b);
        assert_eq!(len, local_of(&sp, b, b), "seed={seed} {sp:?} 素材 {b}：timeline_len 和 local_of 对不上");
        if let Speed::Constant(s) = sp {
            assert!((len as f64 - b as f64 / s).abs() <= 0.5 + 1e-6, "seed={seed} {s}x 素材 {b} 长 {len}，不是四舍五入");
        }
        let local = r.range(0, len);
        let off = r.range(0, b);
        let (back_l, back_o) = (local_of(&sp, b, src_offset(&sp, b, local)), src_offset(&sp, b, local_of(&sp, b, off)));
        let (tl, to) = match sp {
            Speed::Constant(s) => ((0.5 / s + 0.5 + 1e-9).floor() as Us, (0.5 * s + 0.5 + 1e-9).floor() as Us),
            _ => (6, 6),
        };
        assert!((back_l - local).abs() <= tl, "seed={seed} {sp:?} 素材长 {b} 时间线 {local} 来回成 {back_l}");
        assert!((back_o - off).abs() <= to, "seed={seed} {sp:?} 素材长 {b} 素材 {off} 来回成 {back_o}");
    });
}

#[test]
fn moment_at_is_bounded_monotone_mirrored_and_invertible() {
    cases("moment_at", 0x7600_0000, 6000, |r, seed| {
        let kind = r.below(3);
        let len = curve_src_len(r).max(2);
        let src_in = r.range(0, 5_000_000);
        let src = match kind {
            2 => Source::Image { path: "a.png".into() },
            _ => Source::Video { path: "a.mp4".into(), duration: Some(src_in + len + 10) },
        };
        let mut c = Clip::new("c".into(), src, r.range(0, 10_000_000), src_in, src_in + len);
        c.speed = if kind == 0 { Speed::Curve(rand_curve(r)) } else { Speed::Constant(rand_constant(r)) };
        c.reverse = r.chance(0.5);
        if c.len() < 1 {
            return;
        }
        let why = format!("seed={seed} {:?} {:?} 素材 {}–{} 开头 {} 倒放 {}", c.source.label(), c.speed, c.src_in, c.src_out, c.start, c.reverse);
        if kind == 2 {
            assert_eq!(c.len(), c.src_len(), "{why}：图片长度不该吃倍速");
        }
        let first = if c.reverse { c.src_out } else { c.src_in };
        assert_eq!(c.moment_at(c.start), first, "{why}：开头不是入点");
        let mut mirror = c.clone();
        mirror.reverse = !c.reverse;
        let mut ts: Vec<Us> = (0..12).map(|_| r.range(c.start - 1000, c.end() + 1000)).collect();
        ts.sort();
        let mut prev: Option<Us> = None;
        for &t in &ts {
            let m = c.moment_at(t);
            assert!(m >= c.src_in && m <= c.src_out, "{why}：{t} 取到 {m} 出了入出点");
            if let Some(p) = prev {
                assert!(if c.reverse { m <= p } else { m >= p }, "{why}：{t} 处倒着走了");
            }
            prev = Some(m);
            assert_eq!(m - c.src_in, c.src_out - mirror.moment_at(t), "{why}：{t} 处倒放不是镜像");
            if t >= c.start && t < c.end() {
                let back = c.time_of_moment(m).unwrap_or_else(|| panic!("{why}：{m} 找不到位置"));
                let tol = match c.speed {
                    Speed::Constant(s) if kind != 2 => (0.5 / s + 0.5 + 1e-9).floor() as Us + 1,
                    Speed::Curve(_) => 7,
                    _ => 1,
                };
                assert!((back - t).abs() <= tol, "{why}：{t} → 素材 {m} → {back}");
            }
        }
        assert_eq!(c.time_of_moment(c.src_in - 1), None, "{why}");
        assert_eq!(c.time_of_moment(c.src_out + 1), None, "{why}");
    });
}

fn rand_layered(r: &mut Rng) -> Project {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = false;
    for (id, kind) in [("v2", TrackKind::Video), ("a1", TrackKind::Audio), ("v3", TrackKind::Video), ("x1", TrackKind::Text)] {
        p.tracks.push(Track::new(id.into(), kind));
    }
    p.tracks[3].hidden = r.chance(0.5);
    let mut n = 0;
    for ti in 0..p.tracks.len() {
        let kind = p.tracks[ti].kind;
        let mut t = r.range(0, 400_000);
        let mut prev_len = 0;
        for k in 0..r.range(1, 6) {
            let gap = if k > 0 && r.chance(0.6) { 0 } else { r.range(1, 900_000) };
            n += 1;
            let len = r.range(1, 3_000_000);
            let src = match kind {
                TrackKind::Text => Source::Text(Box::new(TextContent { text: "字".into(), ..Default::default() })),
                TrackKind::Audio => Source::Audio { path: "a.m4a".into(), duration: Some(100_000_000), stream: None },
                _ if r.chance(0.3) => Source::Image { path: "i.png".into() },
                _ => Source::Video { path: "v.mp4".into(), duration: Some(100_000_000) },
            };
            let src_in = if src.is_still() { 0 } else { r.range(0, 50_000_000) };
            let mut c = Clip::new(format!("k{n}").into(), src, t + gap, src_in, src_in + len);
            if c.takes_speed() {
                c.speed = if r.chance(0.3) { Speed::Curve(rand_curve(r)) } else { Speed::Constant(r.pick(&[1.0, 0.5, 2.0, 0.3])) };
                c.reverse = r.chance(0.3);
            }
            if c.len() < 1 || c.end() > 100_000_000 {
                continue;
            }
            c.disabled = r.chance(0.15);
            if gap == 0 && kind == TrackKind::Video && prev_len > 0 && r.chance(0.6) {
                c.transition = Some(Transition { kind: "dissolve".into(), duration: r.range(1, prev_len.min(c.len())) });
            }
            t = c.end();
            prev_len = c.len();
            p.tracks[ti].clips.push(c);
        }
    }
    apply(&p, &[Op::SetProject { path: "/name".into(), value: serde_json::json!("层") }]).expect("造的草稿不合法").project
}

#[test]
fn layers_at_matches_visible_spans_and_transition_rules() {
    cases("layers_at", 0x7700_0000, 400, |r, seed| {
        let p = rand_layered(r);
        let end = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(0);
        let mut ts: Vec<Us> = (0..40).map(|_| r.range(0, end + 600_000)).collect();
        for c in p.tracks.iter().flat_map(|t| &t.clips) {
            ts.extend([c.start - 1, c.start, c.end() - 1, c.end()]);
            if let Some(tr) = &c.transition {
                let (a, b) = (c.start - tr.duration / 2, c.start + tr.duration - tr.duration / 2);
                ts.extend([a - 1, a, b - 1, b]);
            }
        }
        for t in ts.into_iter().filter(|&t| t >= 0) {
            let ls = layers_at(&p, t);
            let why = format!("seed={seed} t={t}");
            let idx = |id: &Id| p.tracks.iter().position(|x| &x.id == id).unwrap();
            assert!(ls.windows(2).all(|w| idx(&w[0].track) <= idx(&w[1].track)), "{why}：图层没按轨道从下到上");
            for (ti, track) in p.tracks.iter().enumerate() {
                let mine: Vec<_> = ls.iter().filter(|l| l.track == track.id).collect();
                if !track.kind.is_visual() || track.hidden {
                    assert!(mine.is_empty(), "{why}：{} 不该出画面", track.id);
                    continue;
                }
                for (ci, c) in track.clips.iter().enumerate() {
                    let shown = mine.iter().any(|l| l.clip == c.id);
                    let span = clip_visible_span(track, ci).is_some_and(|(a, b)| t >= a && t < b);
                    assert_eq!(shown, span, "{why}：{} 在图层里={shown}，可见区间说={span}（{:?}）", c.id, clip_visible_span(track, ci));
                }
                assert!(mine.len() <= 2, "{why}：{} 一条轨叠了 {} 层", track.id, mine.len());
                if mine.len() == 2 {
                    let (i, j) = (track.clips.iter().position(|c| c.id == mine[0].clip).unwrap(), track.clips.iter().position(|c| c.id == mine[1].clip).unwrap());
                    assert_eq!(j, i + 1, "{why}：两层不是相邻两段");
                    let (a, b) = (mine[0].transition.as_ref().unwrap(), mine[1].transition.as_ref().unwrap());
                    assert!(track.clips[j].transition.is_some() && track.clips[i].end() == track.clips[j].start, "{why}：没转场的接缝叠了两层");
                    assert_eq!((a.side, b.side), (query::TransitionSide::Outgoing, query::TransitionSide::Incoming), "{why}");
                    assert_eq!((&a.other, &b.other), (&track.clips[j].id, &track.clips[i].id), "{why}");
                    assert!(a.progress == b.progress && (0.0..1.0).contains(&a.progress), "{why}：进度 {} / {}", a.progress, b.progress);
                }
                for l in &mine {
                    let ci = track.clips.iter().position(|c| c.id == l.clip).unwrap();
                    let c = &track.clips[ci];
                    assert!(!c.disabled, "{why}：停用的 {} 出来了", c.id);
                    if let Some(st) = &l.transition {
                        assert!((0.0..1.0).contains(&st.progress), "{why}：{} 的转场进度 {} 不在 0–1 里", c.id, st.progress);
                        let other = track.clips.iter().find(|x| x.id == st.other).unwrap_or_else(|| panic!("{why}：{} 转场对面的 {} 不在这条轨上", c.id, st.other));
                        assert!(other.disabled || mine.iter().any(|m| m.clip == st.other), "{why}：{} 在转场里，对面的 {} 却没出来", c.id, st.other);
                    }
                    assert_eq!((l.local, l.len), (t - c.start, c.len()), "{why}：{} 的 local/len", c.id);
                    if t >= c.start && t < c.end() {
                        assert_eq!(l.source_time, c.moment_at(t), "{why}：{} 素材时刻", c.id);
                    } else {
                        assert_eq!(l.source_time, moment_ext(c, t), "{why}：{} 转场伸出去那截的素材时刻", c.id);
                    }
                    if !c.source.is_still() {
                        let (lo, hi) = clip_visible_source_span(track, ci).unwrap();
                        assert!(l.source_time >= lo && l.source_time <= hi, "{why}：{} 取素材 {} 出了可见素材范围 {lo}–{hi}", c.id, l.source_time);
                    }
                }
                let _ = ti;
            }
        }
    });
}

#[test]
fn layers_counterexample_still_clip_source_time_goes_negative() {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = false;
    let v = Clip::new("v".into(), Source::Video { path: "v.mp4".into(), duration: Some(5_000_000) }, 0, 0, 1_000_000);
    let mut i = Clip::new("i".into(), Source::Image { path: "i.png".into() }, 1_000_000, 0, 1_000_000);
    i.transition = Some(Transition { kind: "dissolve".into(), duration: 500_000 });
    p.tracks[0].clips = vec![v, i];
    let l = layers_at(&p, 999_999).into_iter().find(|l| l.clip.as_str() == "i").unwrap();
    let (lo, hi) = clip_visible_source_span(&p.tracks[0], 1).unwrap();
    assert!(l.source_time >= lo && l.source_time <= hi, "图片在 999999 取素材 {}，可见素材范围 {lo}–{hi}", l.source_time);
}


fn json_close(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value as V;
    match (a, b) {
        (V::Number(x), V::Number(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(i), Some(j)) => i == j,
            _ => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                x == y || (x - y).abs() <= 4.0 * f64::EPSILON * x.abs().max(y.abs())
            }
        },
        (V::Array(x), V::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_close(p, q)),
        (V::Object(x), V::Object(y)) => x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| json_close(p, q))),
        _ => a == b,
    }
}

fn ids_of(p: &Project, inner: bool) -> Vec<Id> {
    fn walk(tracks: &[Track], inner: bool, out: &mut Vec<Id>) {
        for t in tracks {
            out.push(t.id.clone());
            for c in &t.clips {
                out.push(c.id.clone());
                if let (Source::Compound { tracks }, None, true) = (&c.source, &c.timeline, inner) {
                    walk(tracks, inner, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.tracks, inner, &mut out);
    out.extend(p.markers.iter().map(|m| m.id.clone()));
    for tl in &p.timelines {
        out.push(tl.id.clone());
        if let Some(b) = &tl.body {
            walk(&b.tracks, inner, &mut out);
            out.extend(b.markers.iter().map(|m| m.id.clone()));
        }
    }
    out
}

fn fuzz_base(r: &mut Rng) -> Project {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = r.chance(0.5);
    p.settings.linkage = r.chance(0.7);
    let video = || Source::Video { path: "v.mp4".into(), duration: Some(60_000_000) };
    let mut t = 0;
    for k in 0..r.range(2, 5) {
        let src_in = r.range(0, 30_000_000);
        let mut c = Clip::new(format!("m{k}").into(), video(), t, src_in, src_in + r.range(300_000, 8_000_000));
        c.speed = match r.below(3) {
            0 => Speed::Curve(rand_curve(r)),
            1 => Speed::Constant(rand_constant(r).clamp(0.25, 4.0)),
            _ => Speed::Constant(1.0),
        };
        c.reverse = r.chance(0.3);
        if k > 0 && r.chance(0.5) {
            c.transition = Some(Transition { kind: "dissolve".into(), duration: 200_000 });
        }
        t = c.end();
        p.tracks[0].clips.push(c);
    }
    let mut v2 = Track::new("v2".into(), TrackKind::Video);
    v2.clips.push(Clip::new("p1".into(), video(), r.range(0, t), 0, 2_000_000));
    let mut x1 = Track::new("x1".into(), TrackKind::Text);
    x1.clips.push(Clip::new("w1".into(), Source::Text(Box::new(TextContent { text: "标题".into(), ..Default::default() })), r.range(0, t), 0, 1_500_000));
    let mut a1 = Track::new("a1".into(), TrackKind::Audio);
    a1.clips.push(Clip::new("b1".into(), Source::Audio { path: "m.mp3".into(), duration: Some(200_000_000), stream: None }, 0, 0, t.max(1)));
    let mut cap = Track::new("cc".into(), TrackKind::Caption);
    cap.clips.push(Clip::new("q1".into(), Source::Cue(CueContent { text: "一句".into(), ..Default::default() }), 0, 0, 900_000));
    cap.clips.push(Clip::new("q2".into(), Source::Cue(CueContent { text: "两句".into(), ..Default::default() }), 1_000_000, 0, 800_000));
    p.tracks.extend([v2, x1, a1, cap]);
    p.markers.push(Marker { id: "mk1".into(), at: r.range(0, t), label: "看".into(), color: None });
    p.next_id = r.pick(&[0, 1, 5, 100]);
    apply(&p, &[Op::SetProject { path: "/name".into(), value: serde_json::json!("随便剪") }]).expect("起始草稿不合法").project
}

fn rand_clip(r: &mut Rng) -> Clip {
    let len = r.range(1, 4_000_000);
    let mut c = match r.below(4) {
        0 => Clip::new(Id::default(), Source::Image { path: "i.png".into() }, 0, 0, len),
        1 => Clip::new(Id::default(), Source::Text(Box::new(TextContent { text: "字".into(), ..Default::default() })), 0, 0, len),
        2 => Clip::new(Id::default(), Source::Audio { path: "s.wav".into(), duration: Some(30_000_000), stream: None }, 0, 0, len.min(30_000_000)),
        _ => Clip::new(Id::default(), Source::Video { path: "n.mp4".into(), duration: Some(30_000_000) }, 0, 0, len.min(30_000_000)),
    };
    if c.takes_speed() && r.chance(0.3) {
        c.speed = Speed::Constant(rand_constant(r).clamp(0.25, 4.0));
    }
    c
}

fn rand_op(r: &mut Rng, p: &Project) -> Op {
    let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
    let pick_clip = |r: &mut Rng| -> Id { if clips.is_empty() || r.chance(0.05) { "没有".into() } else { r.pick(&clips).id.clone() } };
    let pick_track = |r: &mut Rng| -> Id { if r.chance(0.03) { "没有".into() } else { r.pick(&p.tracks).id.clone() } };
    let end = query::duration(p).max(1_000_000);
    let time = |r: &mut Rng| -> Us {
        match r.below(4) {
            0 if !clips.is_empty() => {
                let c = r.pick(&clips);
                r.pick(&[c.start, c.end(), c.start + 1, c.end() - 1, (c.start + c.end()) / 2]) + r.range(-3, 3)
            }
            1 => r.range(-100_000, 100_000),
            _ => r.range(0, end + 2_000_000),
        }
    };
    let taken = |r: &mut Rng| -> Option<Id> {
        match r.below(6) {
            0 => ids_of(p, false).first().cloned(),
            1 => Some(format!("z{}", r.below(1000)).into()),
            _ => None,
        }
    };
    match r.below(30) {
        0 | 1 => Op::AddClip { track: pick_track(r), clip: Clip { start: time(r), ..rand_clip(r) } },
        2 => Op::InsertClip { track: pick_track(r), at: time(r), clip: rand_clip(r) },
        3 => Op::OverwriteClip { track: pick_track(r), at: time(r), clip: rand_clip(r) },
        4 | 5 => Op::Split { clip: pick_clip(r), at: time(r) },
        6 => Op::Delete { clips: vec![pick_clip(r)], ripple: r.chance(0.5) },
        7 | 8 => Op::Trim { clip: pick_clip(r), edge: if r.chance(0.5) { Edge::Start } else { Edge::End }, to: time(r), ripple: r.chance(0.5) },
        9 => Op::Move { clip: pick_clip(r), start: time(r), track: r.chance(0.3).then(|| pick_track(r)) },
        10 => Op::Slip { clip: pick_clip(r), by: r.range(-2_000_000, 2_000_000) },
        11 => Op::SetSpeed { clip: pick_clip(r), speed: if r.chance(0.5) { Speed::Curve(rand_curve(r)) } else { Speed::Constant(rand_constant(r)) }, ripple: r.chance(0.5) },
        12 => {
            let a = time(r);
            Op::CutRange { start: a, end: a + r.range(-10, 3_000_000) }
        }
        13 => Op::Freeze { clip: pick_clip(r), at: time(r), duration: r.range(-1, 3_000_000), id: taken(r) },
        14 => Op::Reverse { clip: pick_clip(r) },
        15 => Op::AddTransition { clip: pick_clip(r), kind: "dissolve".into(), duration: r.range(-1, 1_500_000) },
        16 => Op::Duplicate { clips: vec![pick_clip(r)] },
        17 => Op::DetachAudio { clip: pick_clip(r), id: taken(r) },
        18 => Op::AddMarker { at: time(r), label: "标".into(), id: taken(r) },
        19 => Op::AddTrack { kind: r.pick(&[TrackKind::Video, TrackKind::Audio, TrackKind::Text, TrackKind::Caption]), at: Some(r.range(0, 6) as usize), name: String::new(), id: taken(r) },
        20 => Op::Link { clips: vec![pick_clip(r), pick_clip(r)] },
        21 => Op::Unlink { clips: vec![pick_clip(r)] },
        22 => Op::MakeCompound { clips: vec![pick_clip(r)], id: taken(r) },
        23 => Op::BreakCompound { clip: pick_clip(r) },
        24 => Op::SetProject { path: r.pick(&["/settings/magnet".to_string(), "/settings/linkage".to_string()]), value: serde_json::json!(r.chance(0.5)) },
        25 => Op::Paste { track: pick_track(r), at: time(r), clips: clips.iter().take(r.range(1, 2) as usize).map(|c| (*c).clone()).collect() },
        26 => Op::SetKeyframe { clip: pick_clip(r), prop: Prop::Opacity, at: time(r), value: r.unit(), ease: Default::default() },
        27 => Op::AddTimeline { name: None, id: taken(r) },
        28 => match p.timelines.first() {
            Some(tl) => Op::SwitchTimeline { timeline: r.pick(&p.timelines).id.clone().max(tl.id.clone()) },
            None => Op::RemoveTransition { clip: pick_clip(r) },
        },
        _ => Op::SetTrack { track: pick_track(r), path: "/locked".into(), value: serde_json::json!(r.chance(0.2)) },
    }
}

fn hard_rules(why: &str, p: &Project) {
    for t in &p.tracks {
        for (i, c) in t.clips.iter().enumerate() {
            assert!(c.start >= 0 && c.len() >= 1 && c.src_in < c.src_out, "{why}：{} 开头 {} 长 {} 素材 {}–{}", c.id, c.start, c.len(), c.src_in, c.src_out);
            assert!(curve_ok(c), "{why}：{} 曲线不合法", c.id);
            if i > 0 {
                let prev = &t.clips[i - 1];
                assert!(prev.start <= c.start && prev.end() <= c.start, "{why}：{} 上 {} 和 {} 没排好或重叠", t.id, prev.id, c.id);
            }
            if let Some(tr) = &c.transition {
                let prev = &t.clips[i.checked_sub(1).unwrap_or_else(|| panic!("{why}：第一段 {} 带了转场", c.id))];
                assert!(t.kind == TrackKind::Video && prev.end() == c.start && tr.duration >= 1 && tr.duration <= prev.len().min(c.len()), "{why}：{} 的转场不在接缝上或时长 {} 不对", c.id, tr.duration);
            }
        }
    }
    if p.settings.magnet {
        if let Some(m) = p.tracks.iter().find(|t| t.main && !t.locked) {
            let mut at = 0;
            for c in &m.clips {
                assert!(c.start >= at && c.start - at < 10, "{why}：磁吸主轨上 {} 开头 {} 没接上前一段（应在 {at}）", c.id, c.start);
                at = c.end();
            }
        }
    }
    let ids = ids_of(p, false);
    let mut seen = std::collections::HashSet::new();
    for id in &ids {
        assert!(seen.insert(id), "{why}：id {id} 重复了");
    }
}

#[test]
fn ids_counterexample_split_compound_duplicates_inner_ids() {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = false;
    p.tracks[0].clips = vec![Clip::new("a".into(), Source::Video { path: "v.mp4".into(), duration: Some(10_000_000) }, 0, 0, 4_000_000)];
    let p = apply(&p, &[Op::MakeCompound { clips: vec!["a".into()], id: Some("k".into()) }]).unwrap().project;
    let q = apply(&p, &[Op::Split { clip: "k".into(), at: 2_000_000 }]).unwrap();
    let right = q.created[0].clone();
    let left_open = apply(&q.project, &[Op::BreakCompound { clip: "k".into() }]).unwrap().project;
    let both = apply(&left_open, &[Op::BreakCompound { clip: right }]);
    assert!(both.is_ok(), "解开右半段：{:?}", both.err());
}

#[test]
fn random_edits_never_crash_keep_hard_rules_fresh_ids_undo_and_reload() {
    cases("随便剪", 0x7800_0000, 260, |r, seed| {
        let mut p = fuzz_base(r);
        hard_rules(&format!("seed={seed} 起始草稿"), &p);
        for step in 0..30 {
            let op = rand_op(r, &p);
            let why = format!("seed={seed} 第{step}步 {}", serde_json::to_string(&op).unwrap());
            let got = catch_unwind(AssertUnwindSafe(|| apply(&p, &[op.clone()]))).unwrap_or_else(|_| panic!("{why}：崩了"));
            let Ok(a) = got else { continue };
            let q = a.project;
            hard_rules(&why, &q);
            let before: std::collections::HashSet<Id> = ids_of(&p, true).into_iter().collect();
            let mut fresh = std::collections::HashSet::new();
            for id in &a.created {
                assert!(!before.contains(id) && fresh.insert(id.clone()), "{why}：新起的 id {id} 以前用过或重复");
            }
            assert!(q.next_id >= p.next_id, "{why}：next_id 倒退了");
            let back = apply(&q, &a.inverse).unwrap_or_else(|e| panic!("{why}：撤销失败：{e}")).project;
            assert!(back == p, "{why}：撤销后跟原来不一样");
            let text = q.to_json();
            let loaded = Project::from_json(&text).unwrap_or_else(|e| panic!("{why}：存了读不回来：{e}"));
            assert!(json_close(&serde_json::to_value(&loaded).unwrap(), &serde_json::to_value(&q).unwrap()), "{why}：读回来内容变了");
            p = q;
        }
    });
}



fn full_text_style() -> TextStyle {
    TextStyle {
        strokes: vec![Stroke { color: Color::BLACK, width: 0.1 }],
        shadows: vec![Shadow { color: Color::BLACK, x: 0.05, y: 0.05, blur: 0.1 }],
        background: Some(TextBox { paint: Paint::Solid(Color::BLACK), opacity: 0.5, radius: 0.2, pad_x: 0.3, pad_y: 0.1 }),
        ..Default::default()
    }
}

fn full_anims() -> Animations {
    let a = |n: &str| Some(Anim { name: n.into(), duration: 500_000 });
    Animations { enter: a("in-fade"), exit: a("out-fade"), looped: a("loop-push") }
}

fn full_caption() -> CaptionStyle {
    CaptionStyle { text: full_text_style(), second: Some(full_text_style()), max_width: Some(0.84), anim: full_anims(), ..Default::default() }
}

fn fields_sample() -> Project {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = false;
    let mut v = Clip::new("v".into(), Source::Video { path: "v.mp4".into(), duration: Some(10_000_000) }, 0, 0, 1_000_000);
    v.visual.mask = Some(Mask { shape: MaskShape::Ellipse, x: 0.0, y: 0.0, w: 0.5, h: 0.5, rotation: 0.0, feather: 0.0, radius: 0.0, invert: false });
    v.visual.stroke = Some(ClipStroke { color: Color::WHITE, width: 2.0, position: StrokePosition::Inside, style: StrokeStyle::Solid });
    v.visual.mask_stroke = v.visual.stroke.clone();
    v.visual.shadow = Some(Shadow { color: Color::BLACK, y: 8.0, blur: 24.0, ..Default::default() });
    v.visual.inner_shadow = Some(InnerShadow { color: Color::BLACK, y: 4.0, blur: 12.0, ..Default::default() });
    v.visual.fade = Some(EdgeFade { left: true, size: 15.0, ..Default::default() });
    v.visual.filter = Some(FilterRef { name: "cream".into(), intensity: 1.0 });
    v.visual.anim = full_anims();
    let bend = vec![[0.5, 0.6]];
    v.visual.curves = Curves { master: bend.clone(), red: bend.clone(), green: bend.clone(), blue: bend };
    p.tracks[0].clips.push(v);
    let mut x = Track::new("x".into(), TrackKind::Text);
    let text = TextContent { text: "字字".into(), style: full_text_style(), max_width: Some(0.75), word_art: None, runs: vec![TextRun { from: 0, to: 1, font: None, size: Some(1.5), weight: Some(700), color: None }] };
    x.clips.push(Clip::new("w".into(), Source::Text(Box::new(text)), 0, 0, 1_000_000));
    let mut cc = Track::new("cc".into(), TrackKind::Caption);
    cc.caption_style = Some(full_caption());
    let mut q = Clip::new("q".into(), Source::Cue(CueContent { text: "一句".into(), ..Default::default() }), 0, 0, 1_000_000);
    q.caption_style = Some(full_caption());
    cc.clips.push(q);
    p.tracks.extend([x, cc]);
    p.stage.motion_blur = Some(MotionBlur::default());
    p.cover = Some(Cover { at: Some(0), main: Some(0), ..Default::default() });
    apply(&p, &[Op::SetProject { path: "/name".into(), value: serde_json::json!("样本") }]).expect("样本草稿不合法").project
}

fn fields_mismatches() -> Vec<String> {
    let m = yunxin_core::fields::manifest();
    let p = fields_sample();
    let mut out = Vec::new();
    for scope in ["clip", "track", "project"] {
        for e in m[scope].as_array().unwrap() {
            let ty = e["type"].as_str().unwrap_or("");
            if ty != "number" && ty != "integer" {
                continue;
            }
            let path = e["path"].as_str().unwrap();
            let on: Vec<String> = match &e["on"] {
                serde_json::Value::String(s) => vec![s.clone()],
                serde_json::Value::Array(a) => a.iter().map(|x| x.as_str().unwrap().to_string()).collect(),
                _ => vec![],
            };
            let target: Option<(Id, serde_json::Value)> = match scope {
                "clip" => {
                    let id = if on.is_empty() || on.iter().any(|k| k == "video") { "v" } else if on.iter().any(|k| k == "text") { "w" } else if on.iter().any(|k| k == "cue") { "q" } else { continue };
                    let c = query::find_clip(&p, &id.into()).unwrap().1;
                    Some((id.into(), serde_json::to_value(c).unwrap()))
                }
                "track" => Some(("cc".into(), serde_json::to_value(&p.tracks[2]).unwrap())),
                _ => Some(("".into(), serde_json::to_value(&p).unwrap())),
            };
            let (id, json) = target.unwrap();
            let ptr = path.split('/').map(|s| if s == "*" { "0" } else { s }).collect::<Vec<_>>().join("/");
            if json.pointer(&ptr).is_none() {
                continue;
            }
            let enforced = e["enforced"].as_bool().unwrap_or(false);
            let d = if ty == "integer" { 1.0 } else { 1e-6 };
            let mut tries: Vec<(f64, bool)> = Vec::new();
            if let Some(x) = e["min"].as_f64() {
                tries.extend([(x, true), (x - d, !enforced)]);
            }
            if let Some(x) = e["min_exclusive"].as_f64() {
                tries.extend([(x, !enforced), (x + d, true)]);
            }
            if let Some(x) = e["max"].as_f64() {
                tries.extend([(x, true), (x + d, !enforced)]);
            }
            if let Some(x) = e["max_exclusive"].as_f64() {
                tries.extend([(x, !enforced), (x - d, true)]);
            }
            for (x, want) in tries {
                let value = if ty == "integer" { serde_json::json!(x as i64) } else { serde_json::json!(x) };
                let op = match scope {
                    "clip" => Op::Set { clip: id.clone(), path: ptr.clone(), value: value.clone() },
                    "track" => Op::SetTrack { track: id.clone(), path: ptr.clone(), value: value.clone() },
                    _ => Op::SetProject { path: ptr.clone(), value: value.clone() },
                };
                let got = apply(&p, &[op]);
                let typed = got.as_ref().err().is_some_and(|e| e.message.contains("不能设成"));
                if got.is_ok() != want && !typed {
                    out.push(format!("{scope} {path} = {value}：表上说 core {}，实际 {}", if want { "收" } else { "拒" }, match &got { Ok(_) => "收了".to_string(), Err(e) => format!("拒了（{}）", e.message) }));
                }
            }
        }
    }
    out
}

const FIELDS_KNOWN: &[&str] = &[
    "clip /source/style/size",
    "clip /caption_style/second/size",
    "clip /caption_style/second/weight",
    "clip /caption_style/text/size",
    "clip /caption_style/text/weight",
    "clip /caption_style/transform/scale_x",
    "clip /caption_style/transform/scale_y",
    "track /caption_style/second/size",
    "track /caption_style/second/weight",
    "track /caption_style/text/size",
    "track /caption_style/text/weight",
    "track /caption_style/transform/scale_x",
    "track /caption_style/transform/scale_y",
    "clip /source/runs/*/size",
    "clip /source/runs/*/to",
    "clip /caption_style/max_width",
];

#[test]
fn fields_manifest_ranges_match_what_core_accepts() {
    let bad = fields_mismatches();
    let new: Vec<&String> = bad.iter().filter(|b| !FIELDS_KNOWN.iter().any(|k| b.starts_with(k))).collect();
    for b in &bad {
        println!("{b}");
    }
    assert!(new.is_empty(), "字段表跟 core 对不上（新出的）：\n{}", new.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
}

#[test]
fn fields_counterexample_enforced_ranges_not_enforced() {
    let bad = fields_mismatches();
    assert!(bad.is_empty(), "字段表跟 core 对不上 {} 条：\n{}", bad.len(), bad.join("\n"));
}

fn value_of(r: &mut Rng, f: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    let id = |r: &mut Rng| -> serde_json::Value { json!(r.pick(&["c1", "t1", "片段 3", "a/b~c", "🙂", "x\"y", "m9"])) };
    match f["type"].as_str().unwrap() {
        "id" => id(r),
        "ids" => json!((0..r.range(0, 3)).map(|_| id(r)).collect::<Vec<_>>()),
        "integer" => json!(r.range(0, 1_000_000_000_000)),
        "number" => json!(r.pick(&[0.0, 1.5, -3.25, 1e-9, 123456.789])),
        "bool" => json!(r.chance(0.5)),
        "string" => json!(r.pick(&["", "名字", "a\nb", "/visual/opacity"])),
        "color" => json!(r.pick(&["#abc", "#A1B2C3", "#A1B2C3D4"])),
        "enum" => r.pick(f["values"].as_array().unwrap()),
        "any" => r.pick(&[json!(1), json!("x"), json!(null), json!({ "a": [1, 2] }), json!(true)]),
        _ => {
            let one = match f["of"].as_str().unwrap().trim_end_matches("[]") {
                "Clip" => json!({ "start": r.range(0, 1000), "src_out": 1_000_000, "source": { "type": "image", "path": "a.png" } }),
                "WordTime" => json!({ "text": "字", "start": 0, "end": 1 }),
                "Crop" => json!({ "left": 0.1 }),
                "Source" => json!({ "type": "image", "path": "b.png" }),
                "Speed" => r.pick(&[json!({ "constant": 2.0 }), json!({ "curve": [[0.0, 1.0], [1.0, 2.0]] })]),
                "CueInput" => json!({ "start": 0, "end": 1_000_000, "text": "字" }),
                other => panic!("操作表里有没见过的类型 {other}"),
            };
            if f["type"] == "array" { json!([one]) } else { one }
        }
    }
}

#[test]
fn ops_manifest_matches_the_real_parser() {
    use serde_json::json;
    let m = yunxin_core::ops_manifest::manifest();
    let ops = m["ops"].as_object().unwrap();
    assert_eq!(ops.len() + 1, yunxin_core::ops_manifest::names().len(), "表上的操作 + patch 应该正好是 core 认得的全部");
    cases("操作表", 0x7900_0000, 300, |r, seed| {
        for (name, spec) in ops {
            let fields = spec["fields"].as_object().unwrap();
            let required: Vec<&str> = spec["required"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
            let mut full = json!({ "op": name });
            for (k, f) in fields {
                full[k] = value_of(r, f);
                if k == "color" {
                    assert_eq!(f["type"], "color");
                }
            }
            let why = format!("seed={seed} {full}");
            let op: Op = serde_json::from_value(full.clone()).unwrap_or_else(|e| panic!("{why}：照表填满读不进：{e}"));
            let again: Op = serde_json::from_value(serde_json::to_value(&op).unwrap()).unwrap_or_else(|e| panic!("{why}：写出去读不回来：{e}"));
            assert_eq!(again, op, "{why}：写出去再读不一样");
            for k in fields.keys() {
                let mut less = full.clone();
                less.as_object_mut().unwrap().remove(k);
                let got = serde_json::from_value::<Op>(less);
                assert_eq!(got.is_err(), required.contains(&k.as_str()), "{why}：去掉 {k}：{got:?}");
            }
            let extra = r.pick(&["rippl", "额外", "x y", "a.b", "ID", "__proto__"]);
            if !fields.contains_key(extra) {
                let mut more = full.clone();
                more[extra] = json!(1);
                let e = serde_json::from_value::<Op>(more).expect_err(&format!("{why}：多了 {extra} 却读进来了")).to_string();
                assert!(e.contains(&format!("没有 {extra} 这一项")) || e.contains(&format!("多了 {extra}")), "{why}：多了 {extra}，报错没点名：{e}");
            }
            for (k, f) in fields {
                let mut bad = full.clone();
                match f["type"].as_str().unwrap() {
                    "enum" => bad[k] = json!("~不认得~"),
                    "integer" => bad[k] = json!(1.5),
                    "number" => {
                        bad[k] = json!(3);
                        assert!(serde_json::from_value::<Op>(bad).is_ok(), "{why}：number 字段 {k} 给整数读不进");
                        continue;
                    }
                    _ => continue,
                }
                assert!(serde_json::from_value::<Op>(bad).is_err(), "{why}：{k} 给了不对的值却读进来了");
            }
        }
    });
}

#[test]
fn ops_counterexample_unknown_field_with_backtick_is_misnamed() {
    let e = serde_json::from_value::<Op>(serde_json::json!({ "op": "delete", "clips": ["c1"], "a`b": 1 })).unwrap_err().to_string();
    assert!(e.contains("没有 a`b 这一项"), "实际：{e}");
}

#[test]
fn ops_counterexample_color_field_is_listed_as_any_string() {
    let m = yunxin_core::ops_manifest::manifest();
    let spec = &m["ops"]["set_marker"]["fields"]["color"];
    let read = |c: &str| serde_json::from_value::<Op>(serde_json::json!({ "op": "set_marker", "marker": "m1", "color": c }));
    assert!(read("#A1B2C3").is_ok(), "#RRGGBB 本来就读得进");
    let got = read("red");
    assert!(spec["type"] != "string" || got.is_ok(), "表上写的是 {spec}，给 \"red\" 却读不进：{:?}", got.err().map(|e| e.to_string()));
}



#[test]
fn json_version_gate_exhaustive() {
    let base = serde_json::to_value(fields_sample()).unwrap();
    for v in (0..=1000u64).map(|v| serde_json::json!(v)).chain([serde_json::json!(-1), serde_json::json!("1"), serde_json::json!(1.5), serde_json::json!(null), serde_json::json!(u64::MAX), serde_json::json!(4_294_967_297u64)]) {
        let mut x = base.clone();
        x["version"] = v.clone();
        let ok = Project::from_json(&x.to_string()).is_ok();
        let want = v.as_u64().is_some_and(|n| (1..=SCHEMA_VERSION as u64).contains(&n));
        assert_eq!(ok, want, "version {v}");
    }
    let mut x = base;
    x.as_object_mut().unwrap().remove("version");
    assert!(Project::from_json(&x.to_string()).is_err(), "缺 version 应该拒");
}

#[test]
fn json_floats_settle_after_one_save_and_load() {
    cases("小数存读", 0x7A00_0000, 8_000, |r, seed| {
        let (mut p, _) = scene(Speed::Constant(1.0), (0, 5_000_000), 10_000_000, false, 0);
        let opacity = r.unit();
        let speed = r.log(0.1, 10.0);
        let mut ops = vec![
            Op::Set { clip: "c1".into(), path: "/visual/opacity".into(), value: serde_json::json!(opacity) },
            Op::SetSpeed { clip: "c1".into(), speed: Speed::Constant(speed), ripple: true },
        ];
        if r.chance(0.3) {
            ops = vec![Op::SetSpeed { clip: "c1".into(), speed: Speed::Curve(rand_curve(r)), ripple: true }, ops.remove(0)];
        }
        p = apply(&p, &ops).unwrap_or_else(|e| panic!("seed={seed}：做不成：{e}")).project;
        let p1 = Project::from_json(&p.to_json()).unwrap_or_else(|e| panic!("seed={seed}：存了读不回：{e}"));
        let (j2, p2) = (p1.to_json(), Project::from_json(&p1.to_json()).unwrap());
        let p3 = Project::from_json(&p2.to_json()).unwrap();
        assert!(p2 == p1 && p3 == p1, "seed={seed}：存读第二次、第三次草稿还在变");
        assert_eq!(p2.to_json(), j2, "seed={seed}：存读第二次文字还在变");
        let (o0, o1) = (p.tracks[0].clips[0].visual.opacity, p1.tracks[0].clips[0].visual.opacity);
        assert!((o0 - o1).abs() <= 4.0 * f64::EPSILON * o0.abs().max(1e-300), "seed={seed}：不透明度 {o0} 读回成 {o1}，差太多");
    });
}

#[test]
fn json_counterexample_floats_change_after_save_and_load() {
    let mut p = Project::new(1080, 1920, FPS);
    p.tracks[0].clips = vec![Clip::new("i".into(), Source::Image { path: "i.png".into() }, 0, 0, 1_000_000)];
    let p = apply(&p, &[Op::Set { clip: "i".into(), path: "/visual/opacity".into(), value: serde_json::json!(0.9963266809997597) }]).unwrap().project;
    let back = Project::from_json(&p.to_json()).unwrap();
    let (c, c1) = scene(Speed::Curve(normalize_curve(PRESETS[1]).unwrap()), (0, 7_654_321), 8_000_000, false, 0);
    let cut = split(&c, c1.len() / 3 + 7).unwrap();
    let cut_back = Project::from_json(&cut.to_json()).unwrap();
    all_hold(vec![
        (format!("不透明度 0.9963266809997597 存读后该一位不差，实际 {}", back.tracks[0].clips[0].visual.opacity), back.tracks[0].clips[0].visual.opacity == 0.9963266809997597),
        ("存读后的草稿该跟内存里的相等".to_string(), back == p),
        (format!("曲线片段切开后存读该相等，实际左段曲线 {:?} 读回 {:?}", cut.tracks[0].clips[0].speed, cut_back.tracks[0].clips[0].speed), cut_back == cut),
    ]);
}

#[test]
fn json_counterexample_load_accepts_stage_that_edit_refuses() {
    let mut claims = Vec::new();
    for (path, value) in [("/stage/width", 0u32), ("/stage/height", 0), ("/stage/fps/num", 0), ("/stage/fps/den", 0)] {
        let p = Project::new(1080, 1920, FPS);
        assert!(apply(&p, &[Op::SetProject { path: path.into(), value: serde_json::json!(value) }]).is_err(), "set_project {path}={value} 本来就拒");
        let mut v = serde_json::to_value(&p).unwrap();
        *v.pointer_mut(path).unwrap() = serde_json::json!(value);
        claims.push((format!("草稿文件里 {path}={value} 该读不进，实际读进来了"), Project::from_json(&v.to_string()).is_err()));
    }
    all_hold(claims);
}


#[test]
fn ops_with_huge_but_not_maximal_times_never_crash() {
    let huge = [1i64 << 60, -(1i64 << 60), (1i64 << 60) - 1, 1_000_000_000_000_000, -1_000_000_000_000_000, 0, -1, 1];
    cases("极端时间", 0x7B00_0000, 400, |r, seed| {
        let mut p = fuzz_base(r);
        let base_end = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(0);
        let far = r.chance(0.5).then(|| r.pick(&[1_000_000_000_000_000i64, 1 << 59, 1 << 60]));
        if let Some(f) = far {
            let mut t = Track::new("far".into(), TrackKind::Video);
            t.clips.push(Clip { start: f, ..img("far1", r.pick(&[1, 1_000_000, 1i64 << 40])) });
            p.tracks.push(t);
            p.markers.push(Marker { id: "mfar".into(), at: f + r.range(0, 5), label: String::new(), color: None });
            p = apply(&p, &[Op::SetProject { path: "/name".into(), value: serde_json::json!("远处有一段") }]).expect("远处放一段的草稿不合法").project;
        }
        if let Some(f) = far {
            let fi = p.tracks.len() - 1;
            let a = base_end + r.range(0, 1000);
            let b = r.pick(&[f, f - 1, a + 1, a + (f - a) / 2]);
            let d = b - a;
            let why = format!("seed={seed} 远处 {f}，空白里删 {a}–{b}");
            let q = catch_unwind(AssertUnwindSafe(|| apply(&p, &[Op::CutRange { start: a, end: b }]))).unwrap_or_else(|_| panic!("{why}：崩了")).unwrap_or_else(|e| panic!("{why}：该做得成：{e}")).project;
            let mut want = p.clone();
            want.tracks[fi].clips[0].start -= d;
            want.markers.iter_mut().find(|m| m.id.as_str() == "mfar").unwrap().at -= d;
            assert!(q == want, "{why}：远处的片段该到 {}、标记该到 {}，别的不动；实际片段在 {:?}、标记 {:?}", f - d, want.markers.last().unwrap().at, q.tracks[fi].clips.iter().map(|c| c.start).collect::<Vec<_>>(), q.markers.iter().map(|m| m.at).collect::<Vec<_>>());
            let l = r.pick(&[1, 1_000_000, 1i64 << 59]);
            let why = format!("seed={seed} 远处 {f}，在 {a} 插入长 {l} 的一段");
            let q = catch_unwind(AssertUnwindSafe(|| apply(&p, &[Op::InsertClip { track: "far".into(), at: a, clip: img("hins", l) }]))).unwrap_or_else(|_| panic!("{why}：崩了")).unwrap_or_else(|e| panic!("{why}：该做得成：{e}")).project;
            let got: Vec<(&str, Us, Us)> = q.tracks[fi].clips.iter().map(|c| (c.id.as_str(), c.start, c.len())).collect();
            assert_eq!(got, vec![("hins", a, l), ("far1", f + l, p.tracks[fi].clips[0].len())], "{why}：远处那条轨");
            assert!(q.markers == p.markers, "{why}：插入不该动标记");
            let to = r.pick(&[1i64 << 60, (1i64 << 60) - 1, 1_000_000_000_000_000, 0, 1, a]);
            let why = format!("seed={seed} 远处 {f} 的片段挪到 {to}");
            let q = catch_unwind(AssertUnwindSafe(|| apply(&p, &[Op::Move { clip: "far1".into(), start: to, track: None }]))).unwrap_or_else(|_| panic!("{why}：崩了")).unwrap_or_else(|e| panic!("{why}：该做得成：{e}")).project;
            assert!(q.tracks[fi].clips == vec![Clip { start: to, ..p.tracks[fi].clips[0].clone() }], "{why}：实际在 {:?}", q.tracks[fi].clips.iter().map(|c| c.start).collect::<Vec<_>>());
        }
        let clips: Vec<Id> = p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
        let c = r.pick(&clips);
        let h = r.pick(&huge);
        let img_at = Clip { start: h.max(0), ..img("h", r.pick(&[1, 1i64 << 59, 1_000_000])) };
        for op in [
            Op::Trim { clip: c.clone(), edge: Edge::Start, to: h, ripple: r.chance(0.5) },
            Op::Trim { clip: c.clone(), edge: Edge::End, to: h, ripple: r.chance(0.5) },
            Op::Slip { clip: c.clone(), by: h },
            Op::Move { clip: c.clone(), start: h, track: None },
            Op::Split { clip: c.clone(), at: h },
            Op::Freeze { clip: c.clone(), at: h, duration: h, id: None },
            Op::AddClip { track: t1(), clip: img_at.clone() },
            Op::InsertClip { track: t1(), at: h, clip: img_at.clone() },
            Op::OverwriteClip { track: t1(), at: h, clip: img_at.clone() },
            Op::CutRange { start: h, end: h.saturating_add(r.pick(&huge).abs()) },
            Op::AddMarker { at: h, label: String::new(), id: None },
            Op::SetKeyframe { clip: c.clone(), prop: Prop::X, at: h, value: 1.0, ease: Default::default() },
            Op::AddTransition { clip: c.clone(), kind: "dissolve".into(), duration: h },
        ] {
            let why = format!("seed={seed} {}", serde_json::to_string(&op).unwrap());
            let got = catch_unwind(AssertUnwindSafe(|| apply(&p, &[op.clone()]))).unwrap_or_else(|_| panic!("{why}：崩了"));
            if let Ok(a) = got {
                hard_rules(&why, &a.project);
            }
        }
    });
}

#[test]
fn ops_counterexample_extreme_i64_arguments_overflow() {
    let (p, _) = scene(Speed::Constant(1.0), (0, 5_000_000), 10_000_000, false, 1_000_000);
    let mut crashed = Vec::new();
    let mut kept = Vec::new();
    for op in [
        Op::Trim { clip: "c1".into(), edge: Edge::End, to: i64::MIN, ripple: false },
        Op::Trim { clip: "c1".into(), edge: Edge::Start, to: i64::MIN, ripple: false },
        Op::Slip { clip: "c1".into(), by: i64::MAX },
        Op::Freeze { clip: "c1".into(), at: 2_000_000, duration: i64::MAX, id: None },
        Op::AddClip { track: t1(), clip: Clip { start: i64::MAX - 10, ..img("x", 1000) } },
        Op::AddClip { track: t1(), clip: Clip::new("x".into(), Source::Image { path: "a.png".into() }, 0, i64::MIN, i64::MAX) },
        Op::InsertClip { track: t1(), at: i64::MAX, clip: img("x", 1000) },
        Op::OverwriteClip { track: t1(), at: i64::MAX, clip: img("x", 1000) },
    ] {
        let brief = serde_json::to_string(&op).unwrap().chars().take(90).collect::<String>();
        match catch_unwind(AssertUnwindSafe(|| apply(&p, &[op.clone()]))) {
            Err(_) => crashed.push(brief),
            Ok(Ok(a)) if a.project.tracks.iter().flat_map(|t| &t.clips).any(|c| c.start.checked_add(c.len()).is_none()) => kept.push(brief),
            Ok(_) => {}
        }
    }
    assert!(crashed.is_empty() && kept.is_empty(), "这些操作崩了：\n{}\n这些操作被收下、留下结尾超出 i64 的片段：\n{}", crashed.join("\n"), kept.join("\n"));
}

#[test]
fn ids_counterexample_next_id_at_u64_max_overflows() {
    let mut p = Project::new(1080, 1920, FPS);
    p.next_id = u64::MAX;
    let p = Project::from_json(&p.to_json()).expect("文件里 next_id 是最大值也读得进");
    let got = catch_unwind(|| apply(&p, &[Op::AddMarker { at: 0, label: String::new(), id: None }]).map(|a| a.created));
    assert!(got.is_ok(), "加个标记就崩了");
}
