
use yunxin_core::*;

const FPS: Fps = Fps::new(30, 1);
const DISSOLVE: Us = 500_000;
const SPEEDS: [f64; 15] = [0.1, 0.111, 0.25, 0.3, 0.333, 0.5, 0.7, 0.99, 1.2, 1.5, 1.75, 2.0, 3.7, 10.0, 100.0];
const RANGES: [(Us, Us); 2] = [(0, 10_000_000), (1_234_567, 8_765_432)];
const CURVES: [&[[f64; 2]]; 5] = [
    &[[0.0, 4.0], [0.25, 0.6], [0.75, 0.6], [1.0, 4.0]],
    &[[0.0, 0.6], [0.18, 0.6], [0.32, 4.0], [0.46, 4.0], [0.58, 0.5], [0.7, 0.5], [0.82, 3.0], [1.0, 3.0]],
    &[[0.0, 1.0], [0.2, 5.0], [0.36, 5.0], [0.46, 0.4], [0.62, 0.4], [0.72, 5.0], [0.86, 5.0], [1.0, 1.0]],
    &[[0.0, 10.0], [0.25, 0.1], [0.75, 0.1], [1.0, 10.0]],
    &[[0.0, 0.1], [0.5, 10.0], [1.0, 0.1]],
];

fn project(speed: Speed, src: (Us, Us), reverse: bool) -> (Project, Clip) {
    let mut p = Project::new(1080, 1920, FPS);
    p.settings.magnet = false;
    let mut c1 = Clip::new("c1".into(), Source::Video { path: "a.mp4".into(), duration: Some(src.1 + 1_000_000) }, 0, src.0, src.1);
    (c1.speed, c1.reverse) = (speed, reverse);
    let mut c2 = Clip::new("c2".into(), Source::Video { path: "b.mp4".into(), duration: Some(10_000_000) }, c1.end(), 0, 3_000_000);
    c2.transition = Some(Transition { kind: "dissolve".into(), duration: DISSOLVE });
    p.tracks[0].clips = vec![c1.clone(), c2];
    (p, c1)
}

fn each_case(mut f: impl FnMut(&str, &Project, &Clip, Us, i64)) {
    let speeds = SPEEDS.iter().map(|&s| (format!("{s}x"), Speed::Constant(s)));
    let curves = CURVES.iter().enumerate().map(|(i, c)| (format!("曲线#{i}"), Speed::Curve(c.to_vec())));
    for (name, speed) in speeds.chain(curves) {
        let k = if let Speed::Constant(s) = speed { (s / 2.0).max(1.0) as Us } else { 1 };
        for reverse in [false, true] {
            for (a, b) in RANGES {
                let src = (a * k, b * k);
                let (p, c1) = project(speed.clone(), src, reverse);
                let frames = FPS.frame_of(c1.end() - 1);
                if frames < 6 {
                    continue;
                }
                let step = (frames / 80).max(1) as usize;
                for n in (1..frames - 3).step_by(step) {
                    f(&format!("{name} reverse={reverse} 素材{src:?} 第{n}帧"), &p, &c1, FPS.time_of(n), n);
                }
            }
        }
    }
}

fn grain(c: &Clip) -> Us {
    match c.speed {
        Speed::Constant(s) if s < 1.0 => (1.0 / s).ceil() as Us,
        Speed::Curve(_) => 10,
        _ => 1,
    }
}

fn view(c: &Clip, m: Us) -> Us {
    if c.reverse { c.src_out - m } else { m - c.src_in }
}

fn same_picture(why: &str, q: &Project, orig: &Clip, (from, to): (Us, Us), cuts: &[Us], map: impl Fn(Us) -> Us) {
    let (f0, f1) = (FPS.frame_of(from), FPS.frame_of(to - 1));
    let mut frames: Vec<i64> = (0..12).map(|i| f0 + (f1 - f0) * i / 11).collect();
    frames.extend(cuts.iter().flat_map(|&c| (-3..=3).map(move |d| FPS.frame_of(c) + d)));
    for k in frames {
        let t = FPS.time_of(k);
        if t < from || t >= to {
            continue;
        }
        let ls = layers_at(q, t);
        let Some(l) = ls.iter().find(|l| l.track == q.tracks[0].id && l.clip.as_str() != "c2") else {
            panic!("{why}：第 {k} 帧（{t}）主轨没画面，闪黑：{:?}", ls.iter().map(|l| &l.clip).collect::<Vec<_>>());
        };
        if l.clip.as_str() == "ov" {
            continue;
        }
        let (t0, half) = (map(t), FPS.frame_us() / 2);
        let want = orig.moment_at(t0);
        let tol = match orig.speed {
            Speed::Constant(s) => s.ceil() as Us + 1,
            Speed::Curve(_) => (orig.moment_at(t0 + half) - orig.moment_at(t0 - half)).abs() / 4,
        };
        assert!((l.source_time - want).abs() <= tol, "{why}：第 {k} 帧放的是素材 {}，原来这一刻是 {want}（容差 {tol}）", l.source_time);
    }
}

fn dissolve_kept(why: &str, clips: &[Clip]) {
    let (last, prev) = (&clips[clips.len() - 1], &clips[clips.len() - 2]);
    assert_eq!(prev.end(), last.start, "{why}：前一段结尾 {} 和下一段开头 {} 没接上", prev.end(), last.start);
    assert_eq!(last.transition.as_ref().map(|t| t.duration), Some(DISSOLVE.min(prev.len())), "{why}：后面的叠化被删或被缩短");
}

#[test]
fn split_every_frame_keeps_cut_seams_transition_and_picture() {
    each_case(|why, p, c1, at, _| {
        let q = apply(p, &[Op::Split { clip: "c1".into(), at }]).unwrap_or_else(|e| panic!("{why}：切不开：{e}")).project;
        let cs = &q.tracks[0].clips;
        assert_eq!(cs.len(), 3, "{why}");
        let (l, r) = (&cs[0], &cs[1]);
        assert_eq!(l.start, 0, "{why}");
        assert_eq!(l.end(), r.start, "{why}：两段中间有缝");
        assert_eq!(r.end(), c1.end(), "{why}：右段结尾挪了");
        match c1.speed {
            Speed::Constant(s) if s >= 1.0 => assert_eq!(l.end(), at, "{why}：切点偏了"),
            Speed::Constant(_) => assert!(l.end() <= at && at - l.end() <= 250, "{why}：切点 {} 偏了（要 {at}）", l.end()),
            Speed::Curve(_) => assert!((l.end() - at).abs() < grain(c1), "{why}：切点 {} 偏了（要 {at}）", l.end()),
        }
        dissolve_kept(why, cs);
        let gap = if c1.reverse { r.src_out - l.src_in } else { r.src_in - l.src_out };
        let s = if let Speed::Constant(s) = c1.speed { s } else { 1.0 };
        assert!(gap.abs() <= (1.5 * s).ceil() as Us, "{why}：两段素材错开 {gap}");
        assert_eq!(view(c1, l.moment_at(l.start)), 0, "{why}：左段开头不是原来的开头");
        same_picture(why, &q, c1, (0, c1.end()), &[at], |t| t);
    });
}

#[test]
fn overwrite_two_frames_every_frame_leaves_no_black_frame() {
    each_case(|why, p, c1, at, n| {
        let b = FPS.time_of(n + 2);
        let ov = Clip::new("ov".into(), Source::Video { path: "ov.mp4".into(), duration: Some(5_000_000) }, 0, 0, b - at);
        let q = apply(p, &[Op::OverwriteClip { track: "t1".into(), at, clip: ov }]).unwrap_or_else(|e| panic!("{why}：覆盖失败：{e}")).project;
        let cs = &q.tracks[0].clips;
        let o = cs.iter().find(|c| c.id.as_str() == "ov").unwrap();
        assert_eq!(o.start, at, "{why}");
        assert!(o.end() <= b && b - o.end() < grain(c1), "{why}：覆盖片段让得太多：结尾 {}", o.end());
        assert!(cs.windows(2).all(|w| w[0].end() <= w[1].start), "{why}：重叠了");
        dissolve_kept(why, cs);
        assert_eq!(cs[cs.len() - 2].end(), c1.end(), "{why}：被覆盖的片段结尾挪了");
        same_picture(why, &q, c1, (0, c1.end()), &[at, b], |t| t);
        let shown: Vec<_> = (n..n + 2).flat_map(|k| layers_at(&q, FPS.time_of(k))).filter(|l| l.clip.as_str() == "ov").collect();
        assert_eq!(shown.len(), 2, "{why}：覆盖的两帧没都放新片段");
    });
}

#[test]
fn cut_range_two_frames_every_frame_keeps_seams_and_picture() {
    each_case(|why, p, c1, at, n| {
        let (a, b) = (at, FPS.time_of(n + 2));
        let q = apply(p, &[Op::CutRange { start: a, end: b }]).unwrap_or_else(|e| panic!("{why}：删不了：{e}")).project;
        let cs = &q.tracks[0].clips;
        assert!(cs.windows(2).all(|w| w[0].end() <= w[1].start), "{why}：重叠了");
        dissolve_kept(why, cs);
        assert_eq!(cs[cs.len() - 2].end(), c1.end() - (b - a), "{why}：删完后段没整体前移 {}", b - a);
        same_picture(why, &q, c1, (0, c1.end() - (b - a)), &[a], |t| if t < a { t } else { t + (b - a) });
    });
}

#[test]
fn trim_head_and_tail_every_frame_keeps_the_other_end() {
    each_case(|why, p, c1, at, _| {
        let g = grain(c1);
        let q = apply(p, &[Op::Trim { clip: "c1".into(), edge: Edge::Start, to: at, ripple: false }]).unwrap_or_else(|e| panic!("{why}：裁头失败：{e}")).project;
        let c = &q.tracks[0].clips[0];
        assert!(c.start <= at && at - c.start < g, "{why}：片头 {} 偏了", c.start);
        dissolve_kept(why, &q.tracks[0].clips);
        same_picture(why, &q, c1, (at, c1.end()), &[at], |t| t);
        let q = apply(p, &[Op::Trim { clip: "c1".into(), edge: Edge::Start, to: at, ripple: true }]).unwrap_or_else(|e| panic!("{why}：波纹裁头失败：{e}")).project;
        assert_eq!(q.tracks[0].clips[0].start, 0, "{why}");
        dissolve_kept(why, &q.tracks[0].clips);
        let q = apply(p, &[Op::Trim { clip: "c1".into(), edge: Edge::End, to: at, ripple: true }]).unwrap_or_else(|e| panic!("{why}：裁尾失败：{e}")).project;
        let c = &q.tracks[0].clips[0];
        assert!(c.start == 0 && c.end() <= at && at - c.end() < g, "{why}：片尾 {} 偏了", c.end());
        dissolve_kept(why, &q.tracks[0].clips);
        same_picture(why, &q, c1, (0, c.end()), &[at], |t| t);
        let to = c1.end() + (c1.end() - at).min(FPS.time_of(3));
        if let Ok(done) = apply(p, &[Op::Trim { clip: "c1".into(), edge: Edge::End, to, ripple: true }]) {
            let c = &done.project.tracks[0].clips[0];
            assert!(c.start == 0 && c.end() <= to && to - c.end() < g, "{why}：拉长后片尾 {} 偏了（要 {to}）", c.end());
            dissolve_kept(why, &done.project.tracks[0].clips);
            if matches!(c1.speed, Speed::Constant(_)) {
                same_picture(why, &done.project, c1, (0, c1.end()), &[c1.end()], |t| t);
            }
        }
    });
}
