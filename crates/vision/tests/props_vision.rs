use yunxin_vision::face::follow::{Thumbs, follow};
use yunxin_vision::face::track::{self, Track, covered, face_frames, face_tracks, grown, iou, mask_frame, merged, oval, shots};
use yunxin_vision::face::{FaceBox, FacePlan, MaskSpec, Pick, Region, SURE, find_leaks, look_size, to_look};
use yunxin_vision::ffmpeg::{cuts_in, facts_of_stream, from_rgba};
use yunxin_vision::separate::{fit_len, wav_frames};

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
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + ((self.next() >> 11) as f64 / (1u64 << 53) as f64) * (hi - lo)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() % xs.len() as u64) as usize]
    }
}

fn bx(x: f64, y: f64, w: f64, h: f64, conf: f64) -> FaceBox {
    FaceBox { x, y, w, h, conf }
}
fn any_box(r: &mut Rng) -> FaceBox {
    bx(r.f(-0.2, 1.1), r.f(-0.2, 1.1), r.f(0.005, 0.6), r.f(0.005, 0.6), r.f(0.0, 1.0))
}
fn near_box(r: &mut Rng, a: &FaceBox) -> FaceBox {
    bx(a.x + r.f(-0.5, 0.5) * a.w, a.y + r.f(-0.5, 0.5) * a.h, a.w * r.f(0.6, 1.6), a.h * r.f(0.6, 1.6), r.f(0.0, 1.0))
}
fn same_box(a: &FaceBox, b: &FaceBox) -> bool {
    (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9 && (a.w - b.w).abs() < 1e-9 && (a.h - b.h).abs() < 1e-9 && a.conf == b.conf
}
fn holds(outer: &FaceBox, b: &FaceBox) -> bool {
    outer.x <= b.x + 1e-12 && outer.y <= b.y + 1e-12 && outer.x + outer.w >= b.x + b.w - 1e-12 && outer.y + outer.h >= b.y + b.h - 1e-12
}
fn shuffled<T: Clone>(r: &mut Rng, v: &[T]) -> Vec<T> {
    let mut v = v.to_vec();
    for i in (1..v.len()).rev() {
        v.swap(i, (r.next() % (i as u64 + 1)) as usize);
    }
    v
}

#[test]
fn iou_is_symmetric_bounded_and_exact_on_nested_and_disjoint() {
    for seed in 1..=20000u64 {
        let mut r = Rng::new(seed);
        let a = any_box(&mut r);
        let b = if r.chance(50) { near_box(&mut r, &a) } else { any_box(&mut r) };
        let (ab, ba) = (iou(&a, &b), iou(&b, &a));
        assert!((0.0..=1.0 + 1e-12).contains(&ab), "seed {seed}: a={a:?} b={b:?} iou={ab}");
        assert_eq!(ab, ba, "seed {seed}: 不对称 a={a:?} b={b:?}");
        assert!((iou(&a, &a) - 1.0).abs() < 1e-9, "seed {seed}: 跟自己不是 1 a={a:?}");
        let far = bx(a.x + a.w + r.f(0.0, 0.5), a.y, r.f(0.01, 0.4), r.f(0.01, 0.4), 0.5);
        assert_eq!(iou(&a, &far), 0.0, "seed {seed}: 隔开了还有重叠 a={a:?} far={far:?}");
        let k = r.f(0.05, 1.0);
        let inner = bx(a.x + a.w * 0.1, a.y + a.h * 0.1, a.w * 0.8 * k, a.h * 0.8, 0.5);
        let want = (inner.w * inner.h) / (a.w * a.h);
        assert!((iou(&a, &inner) - want).abs() < 1e-9, "seed {seed}: 套着的面积比不对 a={a:?} inner={inner:?}");
    }
}

#[test]
fn grown_keeps_center_scales_size_and_composes() {
    for seed in 1..=10000u64 {
        let mut r = Rng::new(seed);
        let b = any_box(&mut r);
        let (k1, k2) = (r.f(1.0, 3.0), r.f(1.0, 3.0));
        let g = grown(&b, k1);
        let ctr = |q: &FaceBox| (q.x + q.w / 2.0, q.y + q.h / 2.0);
        assert!((ctr(&g).0 - ctr(&b).0).abs() < 1e-9 && (ctr(&g).1 - ctr(&b).1).abs() < 1e-9, "seed {seed}: 中心动了 b={b:?} k={k1}");
        assert!((g.w - b.w * k1).abs() < 1e-9 && (g.h - b.h * k1).abs() < 1e-9 && g.conf == b.conf, "seed {seed}: 大小或分数不对");
        assert!(holds(&g, &b), "seed {seed}: 放大后盖不住原框");
        assert!((iou(&b, &g) - 1.0 / (k1 * k1)).abs() < 1e-6, "seed {seed}: 交并比不是 1/k² b={b:?} k={k1}");
        assert!(same_box(&grown(&grown(&b, k1), k2), &grown(&b, k1 * k2)), "seed {seed}: 分两次放大跟一次放大不一样");
        assert!(same_box(&grown(&b, 1.0), &b), "seed {seed}: 放大 1 倍不是原样");
    }
}

#[test]
fn merged_covers_every_scored_box_keeps_top_score_and_ignores_input_order() {
    for seed in 1..=8000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 9) as usize;
        let mut list: Vec<FaceBox> = vec![];
        let mut zero_used = false;
        for i in 0..n {
            let b = if !list.is_empty() && r.chance(50) {
                let j = r.range(0, list.len() as i64 - 1) as usize;
                near_box(&mut r, &list[j])
            } else {
                any_box(&mut r)
            };
            let conf = if !zero_used && r.chance(20) {
                zero_used = true;
                0.0
            } else {
                0.25 + r.f(0.0, 0.5) + i as f64 * 1e-7
            };
            list.push(FaceBox { conf, ..b });
        }
        let m = merged(&list);
        assert!(m.len() <= list.len(), "seed {seed}: 输出比输入多 {list:?}");
        for b in list.iter().filter(|b| b.conf > 0.0) {
            assert!(m.iter().any(|o| holds(o, b)), "seed {seed}: 有分的框 {b:?} 没被任何输出盖住 out={m:?} in={list:?}");
        }
        let top = |l: &[FaceBox]| l.iter().map(|b| b.conf).fold(0.0, f64::max);
        assert_eq!(top(&m), top(&list), "seed {seed}: 最高分变了 in={list:?} out={m:?}");
        for _ in 0..3 {
            assert_eq!(merged(&shuffled(&mut r, &list)), m, "seed {seed}: 输入顺序变了结果就变 in={list:?}");
        }
    }
}

#[test]
fn merged_collapses_duplicates_and_nested_fragments() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let b = bx(r.f(0.0, 0.7), r.f(0.0, 0.7), r.f(0.05, 0.3), r.f(0.05, 0.3), r.f(0.3, 1.0));
        let times = r.range(2, 6) as usize;
        let m = merged(&vec![b; times]);
        assert!(m.len() == 1 && same_box(&m[0], &b), "seed {seed}: 叠 {times} 遍没并成一个 {b:?} -> {m:?}");
        let frag = bx(b.x + b.w * 0.1, b.y + b.h * 0.1, b.w * r.f(0.3, 0.8), b.h * r.f(0.3, 0.8), b.conf * 0.9);
        let m = merged(&[b, frag]);
        assert!(m.len() == 1 && same_box(&m[0], &b), "seed {seed}: 半张脸没并进整张脸（或把框改了） {b:?} {frag:?} -> {m:?}");
    }
}

#[test]
fn mask_frame_is_binary_monotone_and_rect_is_exact() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(1, 120) as usize, r.range(1, 80) as usize);
        assert!(mask_frame(w, h, &[]).iter().all(|&v| v == 0), "seed {seed}: 空遮挡不是全 0");
        let full = mask_frame(w, h, &[Region { x: -0.5, y: -0.5, w: 3.0, h: 3.0, oval: false }]);
        assert!(full.iter().all(|&v| v == 255), "seed {seed}: 盖满画面的方块没挡满 {w}x{h}");
        let mk = |r: &mut Rng| Region { x: r.f(-0.5, 1.2), y: r.f(-0.5, 1.2), w: r.f(0.0, 1.0), h: r.f(0.0, 1.0), oval: r.chance(50) };
        let (a, b) = (mk(&mut r), mk(&mut r));
        let (ma, mab) = (mask_frame(w, h, &[a]), mask_frame(w, h, &[a, b]));
        assert_eq!(ma.len(), w * h);
        assert!(ma.iter().chain(&mab).all(|&v| v == 0 || v == 255), "seed {seed}: 出现 0 和 255 以外的值");
        assert!(ma.iter().zip(&mab).all(|(p, q)| p <= q), "seed {seed}: 多加一块遮挡反而少挡了 a={a:?} b={b:?}");
        let rect = Region { oval: false, ..a };
        let m = mask_frame(w, h, &[rect]);
        for y in 0..h {
            for x in 0..w {
                let (cx, cy) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
                if cx > rect.x && cx < rect.x + rect.w && cy > rect.y && cy < rect.y + rect.h {
                    assert_eq!(m[y * w + x], 255, "seed {seed}: 方块里的像素 ({x},{y}) 没挡 {rect:?} {w}x{h}");
                }
            }
        }
    }
}

#[test]
fn oval_of_a_box_always_covers_the_box_and_empty_mask_covers_nothing() {
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (*r.pick(&[32usize, 64, 160, 320, 640]), *r.pick(&[18usize, 36, 90, 180, 360]));
        let (bw, bh) = (r.f(0.04, 0.5), r.f(0.04, 0.5));
        let b = bx(r.f(0.0, 1.0 - bw), r.f(0.0, 1.0 - bh), bw, bh, 0.9);
        if bw * (w as f64) < 6.0 || bh * (h as f64) < 6.0 {
            continue;
        }
        let m = mask_frame(w, h, &[oval(&b)]);
        assert!(covered(&m, w, h, &b), "seed {seed}: 椭圆没盖住自己的脸框 {b:?} 遮挡图 {w}x{h}");
        assert!(!covered(&mask_frame(w, h, &[]), w, h, &b), "seed {seed}: 什么都没挡却说挡住了 {b:?}");
        let rect = Region { x: b.x - 0.02, y: b.y - 0.02, w: b.w + 0.04, h: b.h + 0.04, oval: false };
        assert!(covered(&mask_frame(w, h, &[rect]), w, h, &b), "seed {seed}: 方块盖住了整个框却说没挡住 {b:?}");
        let half = Region { x: b.x - 0.02, y: b.y - 0.02, w: b.w * 0.3, h: b.h + 0.04, oval: false };
        if w >= 160 {
            assert!(!covered(&mask_frame(w, h, &[half]), w, h, &b), "seed {seed}: 只盖了左边三成却说挡住了 {b:?} {w}x{h}");
        }
    }
}

struct Scene {
    frames: Vec<Vec<FaceBox>>,
    fps: f64,
    cuts: Vec<usize>,
}

fn scene(r: &mut Rng, faces_max: i64, count_hi: i64) -> Scene {
    let count = r.range(1, count_hi) as usize;
    let fps = *r.pick(&[24.0, 25.0, 30.0, 50.0, 60.0]);
    let mut cuts: Vec<usize> = (0..r.range(0, 3)).map(|_| r.range(0, count as i64 + 2) as usize).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let nf = r.range(1, faces_max);
    let mut frames = vec![vec![]; count];
    for _ in 0..nf {
        let (w, h) = (r.f(0.05, 0.2), r.f(0.07, 0.25));
        let (mut x, mut y) = (r.f(0.0, 1.0 - w), r.f(0.0, 1.0 - h));
        let (vx, vy) = (r.f(-0.004, 0.004), r.f(-0.004, 0.004));
        let conf = r.f(0.3, 1.0);
        let p_seen = r.range(20, 100) as u64;
        let (from, to) = (r.range(0, count as i64) as usize, r.range(0, count as i64) as usize);
        for (k, list) in frames.iter_mut().enumerate() {
            x = (x + vx).clamp(0.0, 1.0 - w);
            y = (y + vy).clamp(0.0, 1.0 - h);
            if cuts.contains(&k) {
                x = r.f(0.0, 1.0 - w);
                y = r.f(0.0, 1.0 - h);
            }
            if k >= from.min(to) && k <= from.max(to) && r.chance(p_seen) {
                let b = bx(x, y, w, h, (conf + r.f(-0.1, 0.1)).clamp(0.01, 1.0));
                list.push(b);
                if r.chance(8) {
                    list.push(FaceBox { conf: b.conf * 0.9, ..near_box(r, &b) });
                }
            }
        }
    }
    for list in frames.iter_mut() {
        if r.chance(5) {
            let w = r.f(0.03, 0.15);
            list.push(bx(r.f(0.0, 1.0 - w), r.f(0.0, 0.8), w, w, r.f(0.1, 1.0)));
        }
    }
    Scene { frames, fps, cuts }
}

#[test]
fn face_tracks_partition_shots_respect_gap_and_never_drop_a_sure_face() {
    for seed in 1..=2500u64 {
        let mut r = Rng::new(seed);
        let sc = scene(&mut r, 3, 120);
        let sure = *r.pick(&[0.5, SURE, 0.8]);
        let tracks = face_tracks(&sc.frames, sc.fps, &sc.cuts, sure);
        let n = sc.frames.len();
        let mut starts = vec![0usize];
        starts.extend(sc.cuts.iter().copied().filter(|&c| c > 0 && c < n));
        starts.push(n);
        for (ti, t) in tracks.iter().enumerate() {
            let ctx = format!("seed {seed} track {ti} {t:?} cuts={:?} fps={}", sc.cuts, sc.fps);
            assert!(starts.windows(2).any(|s| s[0] == t.from && s[1] == t.to), "镜头头尾对不上 {ctx}");
            assert!(!t.points.is_empty(), "空的一条 {ctx}");
            assert!(t.points.windows(2).all(|p| p[0].0 < p[1].0), "帧号不是严格递增 {ctx}");
            assert!(t.points.iter().all(|p| p.0 >= t.from && p.0 < t.to), "帧号跑出镜头 {ctx}");
            assert!(t.points.windows(2).all(|p| (p[1].0 - p[0].0) as f64 <= sc.fps * 2.0), "相邻认出相隔超过 2 秒 {ctx}");
            let top = t.points.iter().map(|p| p.1.conf).fold(f64::MIN, f64::max);
            assert!(t.points.len() >= 3 || top >= sure, "留下了只闪一两下又不像的脸 {ctx}");
            for &(k, b) in &t.points {
                assert!(merged(&sc.frames[k]).contains(&b), "点上的框不是这一帧并完以后的框 k={k} b={b:?} {ctx}");
            }
        }
        for k in 0..n {
            let pts = tracks.iter().flat_map(|t| t.points.iter()).filter(|p| p.0 == k).count();
            assert!(pts <= merged(&sc.frames[k]).len(), "seed {seed}: 第 {k} 帧的点比框还多");
            for b in merged(&sc.frames[k]).into_iter().filter(|b| b.conf >= sure) {
                assert!(tracks.iter().any(|t| t.points.iter().any(|p| p.0 == k && p.1 == b)), "seed {seed}: 第 {k} 帧认得准的脸 {b:?} 没进任何一条 cuts={:?} sure={sure}", sc.cuts);
            }
        }
    }
}

#[test]
fn shots_increase_only_at_cut_frames() {
    for seed in 1..=3000u64 {
        let mut r = Rng::new(seed);
        let count = r.range(0, 80) as usize;
        let mut cuts: Vec<usize> = (0..r.range(0, 6)).map(|_| r.range(0, count as i64 + 3) as usize).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let s = shots(count, &cuts);
        assert_eq!(s.len(), count, "seed {seed}");
        for k in 0..count {
            let want = cuts.iter().filter(|&&c| c > 0 && c <= k).count();
            assert_eq!(s[k], want, "seed {seed}: 第 {k} 帧镜头号不对 cuts={cuts:?}");
        }
    }
}

#[test]
fn face_frames_single_track_extent_is_exact_and_stays_in_its_shot() {
    let mut ran = 0;
    for seed in 1..=2500u64 {
        let mut r = Rng::new(seed);
        let sc = scene(&mut r, 2, 150);
        let n = sc.frames.len();
        let tracks = face_tracks(&sc.frames, sc.fps, &sc.cuts, SURE);
        let pad = (sc.fps * 0.3).round() as usize;
        for t in &tracks {
            ran += 1;
            let out = face_frames(n, std::slice::from_ref(t), sc.fps, &sc.cuts, &[]);
            assert_eq!(out.len(), n, "seed {seed}: 帧数不对");
            let (first, last) = (t.points[0].0, t.points.last().unwrap().0);
            let lo = t.from.max(first.saturating_sub(pad));
            let hi = (t.to - 1).min(last + pad);
            let (elo, ehi) = (t.from.max(lo.saturating_sub(2)), (t.to - 1).min(hi + 2));
            for (k, regions) in out.iter().enumerate() {
                let want = usize::from(k >= elo && k <= ehi);
                assert_eq!(regions.len(), want, "seed {seed}: 第 {k} 帧有 {} 块遮挡，应为 {want}。这条脸 {t:?} pad={pad} cuts={:?}", regions.len(), sc.cuts);
            }
            for &(k, b) in &t.points {
                for (w, h) in [(48usize, 27usize), (160, 90), (640, 360)] {
                    if b.w * (w as f64) < 6.0 || b.h * (h as f64) < 6.0 {
                        continue;
                    }
                    assert!(covered(&mask_frame(w, h, &out[k]), w, h, &b), "seed {seed}: 第 {k} 帧认出的脸 {b:?} 没挡住 ({w}x{h})");
                }
            }
        }
    }
    assert!(ran > 500, "有效的脸太少：{ran}");
}

#[test]
fn face_frames_with_arbitrary_rides_still_covers_every_sure_face_and_respects_cuts() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let sc = scene(&mut r, 3, 120);
        let n = sc.frames.len();
        let tracks = face_tracks(&sc.frames, sc.fps, &sc.cuts, SURE);
        let rides: Vec<track::Ride> = tracks
            .iter()
            .map(|t| {
                let mk = |r: &mut Rng, base: FaceBox| -> Vec<Option<FaceBox>> {
                    let len = r.range(0, 60) as usize;
                    let mut v = vec![Some(base)];
                    v.extend((0..len).map(|_| if r.chance(15) { None } else { Some(bx(base.x + r.f(-0.05, 0.05), base.y + r.f(-0.05, 0.05), base.w, base.h, r.f(0.0, 1.0))) }));
                    v
                };
                let (a, b) = (t.points.last().unwrap().1, t.points[0].1);
                track::Ride { ahead: mk(&mut r, a), behind: mk(&mut r, b) }
            })
            .collect();
        let out = face_frames(n, &tracks, sc.fps, &sc.cuts, &rides);
        assert_eq!(out.len(), n);
        let shot = shots(n, &sc.cuts);
        for (k, regions) in out.iter().enumerate() {
            let owners = tracks.iter().filter(|t| k >= t.from && k < t.to && shot[k] == shot[t.from]).count();
            assert!(regions.len() <= owners, "seed {seed}: 第 {k} 帧遮挡 {} 块，比这个镜头里的脸 {owners} 条还多", regions.len());
        }
        for t in &tracks {
            for &(k, b) in &t.points {
                assert!(covered(&mask_frame(160, 90, &out[k]), 160, 90, &b), "seed {seed}: 第 {k} 帧认出的脸 {b:?} 没挡住");
            }
        }
    }
}

fn plan_of(sc: &Scene, sure: f64) -> FacePlan {
    let n = sc.frames.len();
    let tracks: Vec<Track> = face_tracks(&sc.frames, sc.fps, &sc.cuts, sure);
    FacePlan { rate: "30/1".into(), fps: sc.fps, count: n, w: 1280, h: 720, cuts: sc.cuts.clone(), regions: face_frames(n, &tracks, sc.fps, &sc.cuts, &[]), cell: 10, found: sc.frames.clone(), bigger: 1.0, picked: vec![vec![]; n] }
}

#[test]
fn a_plan_built_from_its_own_found_faces_never_reports_a_miss_on_a_clean_recheck() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let sc = scene(&mut r, 3, 100);
        let sure = *r.pick(&[0.5, SURE, 0.8]);
        let plan = plan_of(&sc, sure);
        let n = plan.count;
        let short = r.range(0, n as i64) as usize;
        for after in [vec![vec![]; n], vec![vec![]; short], vec![]] {
            let (miss, still) = find_leaks(&plan, &after, sure);
            assert!(miss.is_empty() && still.is_empty(), "seed {seed}: 干净的复查却报了漏 miss={miss:?} still={still:?} sure={sure} cuts={:?}", sc.cuts);
        }
    }
}

#[test]
fn leaks_are_named_exactly_for_exposed_and_still_recognisable_faces() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let n = r.range(3, 60) as usize;
        let face = bx(r.f(0.1, 0.4), r.f(0.2, 0.5), r.f(0.08, 0.2), r.f(0.1, 0.25), 0.9);
        let sc = Scene { frames: (0..n).map(|_| vec![face]).collect(), fps: 30.0, cuts: vec![] };
        let plan = plan_of(&sc, SURE);
        let away = bx(0.8, 0.8, 0.1, 0.1, r.f(SURE, 1.0));
        let (k_away, k_still, k_weak) = (r.range(0, n as i64 - 1) as usize, r.range(0, n as i64 - 1) as usize, r.range(0, n as i64 - 1) as usize);
        let mut after = vec![vec![]; n];
        after[k_away].push(away);
        after[k_still].push(face);
        after[k_weak].push(FaceBox { conf: SURE - 0.01, ..away });
        let (miss, still) = find_leaks(&plan, &after, SURE);
        assert!(miss.iter().all(|m| m.0 < n) && still.iter().all(|&k| k < n), "seed {seed}: 序号超出帧数");
        assert!(miss.len() == 1 && miss[0].0 == k_away && iou(&miss[0].1, &away) > 0.99, "seed {seed}: 露在外面的脸没被准确点名（或多报了） miss={miss:?} k={k_away}");
        assert_eq!(still.iter().filter(|&&k| k == k_still).count(), 1, "seed {seed}: 遮挡里还认得出的脸没报或报了几次 still={still:?} k={k_still}");
        assert_eq!(still.len(), 1, "seed {seed}: 多报了还认得出 still={still:?}");
    }
}

#[test]
fn every_sure_recheck_box_lands_in_exactly_one_list_and_more_mask_never_adds_misses() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let sc = scene(&mut r, 2, 60);
        let n = sc.frames.len();
        let mut plan = plan_of(&sc, SURE);
        plan.found = vec![vec![]; n];
        let after: Vec<Vec<FaceBox>> = (0..n).map(|_| (0..r.range(0, 3)).map(|_| bx(r.f(0.0, 0.8), r.f(0.0, 0.8), r.f(0.05, 0.2), r.f(0.05, 0.2), r.f(0.3, 1.0))).collect()).collect();
        let (miss, still) = find_leaks(&plan, &after, SURE);
        let want: usize = after.iter().map(|l| merged(l).iter().filter(|b| b.conf >= SURE).count()).sum();
        assert_eq!(miss.len() + still.len(), want, "seed {seed}: 认得准的框数目对不上");
        let mut full = plan.clone();
        full.regions = vec![vec![Region { x: -1.0, y: -1.0, w: 3.0, h: 3.0, oval: false }]; n];
        let (m2, _) = find_leaks(&full, &after, SURE);
        assert!(m2.is_empty(), "seed {seed}: 全画面都挡了还报漏 {m2:?}");
        let (m3, s3) = find_leaks(&plan, &after, 0.9);
        assert!(m3.len() + s3.len() <= miss.len() + still.len(), "seed {seed}: 提高 sure 反而多报");
    }
}

#[test]
fn look_size_is_multiple_of_four_capped_and_keeps_aspect() {
    for w in 1..=1400u32 {
        for h in 1..=1400u32 {
            let (lw, lh) = look_size(w, h);
            assert!(lw % 4 == 0 && lh % 4 == 0 && lw >= 4 && lh >= 4, "{w}x{h} -> {lw}x{lh} 不是 4 的倍数或太小");
            assert!(lw.max(lh) <= 1280, "{w}x{h} -> {lw}x{lh} 长边超过 1280");
            let k = (1280.0 / w.max(h) as f64).min(1.0);
            assert!((lw as f64 - w as f64 * k).abs() <= 4.0 && (lh as f64 - h as f64 * k).abs() <= 4.0, "{w}x{h} -> {lw}x{lh} 偏离缩放结果太多");
            if w.max(h) <= 1280 {
                let round4 = |n: u32| 4usize.max(((n as f64 / 4.0).round() as usize) * 4);
                assert_eq!((lw, lh), (round4(w), round4(h)), "{w}x{h}: 不超 1280 的不该缩放");
            }
        }
    }
    for (w, h) in [(0u32, 0u32), (1, u32::MAX), (u32::MAX, 1), (u32::MAX, u32::MAX), (7680, 4320), (4320, 7680), (100_000, 3)] {
        let (lw, lh) = look_size(w, h);
        assert!(lw % 4 == 0 && lh % 4 == 0 && lw >= 4 && lh >= 4 && lw.max(lh) <= 1280, "{w}x{h} -> {lw}x{lh}");
    }
}

#[test]
fn to_look_has_exact_length_swaps_channels_and_never_leaves_the_input_range() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(1, 40) as usize, r.range(1, 40) as usize);
        let (lw, lh) = if r.chance(20) { (w, h) } else { (r.range(1, 70) as usize, r.range(1, 70) as usize) };
        let img: Vec<u8> = (0..w * h * 4).map(|_| r.range(0, 255) as u8).collect();
        let out = to_look(&img, w, h, lw, lh);
        assert_eq!(out.len(), lw * lh * 3, "seed {seed}: {w}x{h}->{lw}x{lh} 长度不对");
        if (w, h) == (lw, lh) {
            assert_eq!(out, from_rgba(&img, "bgr24"), "seed {seed}: 同尺寸应只是换通道顺序");
        }
        let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
        for p in img.chunks_exact(4) {
            for c in 0..3 {
                lo[c] = lo[c].min(p[c]);
                hi[c] = hi[c].max(p[c]);
            }
        }
        for p in out.chunks_exact(3) {
            for (c, src) in [(0usize, 2usize), (1, 1), (2, 0)] {
                assert!(p[c] >= lo[src] && p[c] <= hi[src], "seed {seed}: 输出 {p:?} 超出输入范围 lo={lo:?} hi={hi:?}");
            }
        }
        let (cr, cg, cb) = (r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8);
        let flat: Vec<u8> = (0..w * h).flat_map(|_| [cr, cg, cb, r.range(0, 255) as u8]).collect();
        assert!(to_look(&flat, w, h, lw, lh).chunks_exact(3).all(|p| p == [cb, cg, cr]), "seed {seed}: 纯色图缩放后变色 {w}x{h}->{lw}x{lh}");
        let ramp: Vec<u8> = (0..w * h).flat_map(|i| [if w > 1 { ((i % w) * 255 / (w - 1)) as u8 } else { 0 }, 0, 0, 255]).collect();
        let o = to_look(&ramp, w, h, lw, lh);
        for y in 0..lh {
            for x in 1..lw {
                assert!(o[(y * lw + x) * 3 + 2] >= o[(y * lw + x - 1) * 3 + 2], "seed {seed}: 渐变倒过来了 {w}x{h}->{lw}x{lh} 第 {y} 行 x={x}");
            }
        }
    }
}

#[test]
fn add_pick_replaces_only_near_duplicates_and_keeps_order() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let mk = |r: &mut Rng| Pick { at: r.range(0, 5_000_000), x: r.f(0.0, 0.8), y: r.f(0.0, 0.8), w: r.f(0.05, 0.2), h: r.f(0.05, 0.2) };
        let mut spec = MaskSpec::default();
        for _ in 0..r.range(0, 6) {
            spec.picks.push(mk(&mut r));
        }
        let before = spec.picks.clone();
        let p = mk(&mut r);
        spec.add_pick(p);
        assert_eq!(*spec.picks.last().unwrap(), p, "seed {seed}: 新框不在末尾");
        assert_eq!(spec.picks.iter().filter(|q| **q == p).count(), 1, "seed {seed}: 新框出现了不止一次");
        let kept: Vec<Pick> = spec.picks[..spec.picks.len() - 1].to_vec();
        let mut it = before.iter();
        assert!(kept.iter().all(|k| it.any(|b| b == k)), "seed {seed}: 留下的不是原来那些或顺序乱了");
        for b in before.iter().filter(|b| (b.at - p.at).abs() > 300_000) {
            assert!(kept.contains(b), "seed {seed}: 时间差很大的旧框被换掉了");
        }
        let twin = Pick { at: p.at + r.range(-100_000, 100_000), x: p.x + p.w * r.f(-0.2, 0.2), y: p.y + p.h * r.f(-0.2, 0.2), ..p };
        let mut s2 = MaskSpec { faces: false, picks: vec![twin] };
        s2.add_pick(p);
        assert_eq!(s2.picks, vec![p], "seed {seed}: 重框同一处没换掉 twin={twin:?} p={p:?}");
        let again = spec.clone();
        spec.add_pick(p);
        assert_eq!(spec, again, "seed {seed}: 同一个框加两次结果变了");
    }
}

#[test]
fn cuts_in_reports_only_isolated_jumps() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 80) as usize;
        let d: Vec<f64> = (0..n).map(|_| if r.chance(10) { r.f(0.0, 1.0) } else { r.f(0.0, 0.05) }).collect();
        let jump = r.f(0.02, 0.3);
        let cuts = cuts_in(&d, jump);
        for &k in &cuts {
            assert!(k >= 1 && k < n && d[k] > jump, "seed {seed}: 切点 {k} 不合格 d={d:?}");
            let around = [-3i64, -2, -1, 1, 2, 3].iter().filter_map(|o| usize::try_from(k as i64 + o).ok().and_then(|i| d.get(i))).fold(0.0f64, |m, &v| m.max(v));
            assert!(d[k] > around * 2.2, "seed {seed}: 切点 {k} 没比周围猛 2.2 倍 d={d:?}");
        }
        assert!(cuts.windows(2).all(|p| p[0] < p[1]), "seed {seed}: 切点不是升序");
        if n >= 8 {
            let k = r.range(4, n as i64 - 4) as usize;
            let mut calm: Vec<f64> = (0..n).map(|_| r.f(0.0, 0.03)).collect();
            calm[k] = 0.5;
            assert_eq!(cuts_in(&calm, 0.09), vec![k], "seed {seed}: 种的尖峰没找到或多找了");
            assert!(cuts_in(&vec![r.f(0.1, 0.9); n], 0.09).is_empty(), "seed {seed}: 每帧差一样大也算了切点");
        }
        assert!(cuts_in(&vec![jump * 0.99; n], jump).is_empty());
    }
}

#[test]
fn facts_of_stream_swaps_on_quarter_turns_and_always_gives_a_sane_rate() {
    let rates = ["30/1", "30000/1001", "25/1", "24/1", "60/1", "120/1", "119880/1000", "1000/1", "0/0", "0/1", "", "abc", "50/1", "240/1", "15/1", "90000/1"];
    for seed in 1..=6000u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(1, 8000) as u64, r.range(1, 8000) as u64);
        let rot = *r.pick(&[0i64, 90, -90, 180, 270, -270, 360, 45]);
        let (real, avg) = (*r.pick(&rates), *r.pick(&rates));
        let mut s = serde_json::json!({"width": w, "height": h, "r_frame_rate": real, "avg_frame_rate": avg});
        if rot != 0 || r.chance(50) {
            s["side_data_list"] = serde_json::json!([{"rotation": rot}]);
        }
        let f = facts_of_stream(&s).unwrap();
        let turned = (rot.abs() % 180) == 90;
        assert_eq!((f.w as u64, f.h as u64), if turned { (h, w) } else { (w, h) }, "seed {seed}: 旋转 {rot} 宽高不对");
        assert!(f.fps > 0.0 && f.fps <= 120.1, "seed {seed}: real={real} avg={avg} -> {} fps={}", f.rate, f.fps);
        let parsed: Vec<f64> = f.rate.split('/').map(|x| x.parse().unwrap()).collect();
        assert!((parsed[0] / parsed.get(1).copied().unwrap_or(1.0) - f.fps).abs() < 1e-9, "seed {seed}: 帧率写法 {} 和数值 {} 对不上", f.rate, f.fps);
    }
    assert!(facts_of_stream(&serde_json::json!({"width": 10})).is_err());
    assert!(facts_of_stream(&serde_json::json!({})).is_err());
    assert!(facts_of_stream(&serde_json::Value::Null).is_err());
}

fn wav_bytes(r: &mut Rng, frames: usize) -> (Vec<u8>, usize, usize) {
    let ch = *r.pick(&[1usize, 2]);
    let bits = *r.pick(&[8usize, 16]);
    let block = ch * bits / 8;
    let data: Vec<u8> = (0..frames * block).map(|_| 1 + r.range(0, 254) as u8).collect();
    let mut b = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
    b.extend((ch as u16).to_le_bytes());
    b.extend(44100u32.to_le_bytes());
    b.extend((44100 * block as u32).to_le_bytes());
    b.extend((block as u16).to_le_bytes());
    b.extend((bits as u16).to_le_bytes());
    for _ in 0..r.range(0, 2) {
        let len = r.range(0, 9) as usize;
        b.extend(b"LIST");
        b.extend((len as u32).to_le_bytes());
        b.extend(vec![b'x'; len]);
        if len % 2 == 1 {
            b.push(0);
        }
    }
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    let start = b.len();
    b.extend(&data);
    let total = (b.len() - 8) as u32;
    b[4..8].copy_from_slice(&total.to_le_bytes());
    (b, block, start)
}

fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-vision-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn fit_len_gives_exact_frame_count_keeps_old_samples_and_headers_consistent() {
    let dir = tmpdir("wav");
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let frames = if r.chance(10) { 0 } else { r.range(0, 3000) as usize };
        let (bytes, block, start) = wav_bytes(&mut r, frames);
        let p = dir.join("a.wav");
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(wav_frames(&p).unwrap(), frames as u64, "seed {seed}: 读帧数不对");
        let target = if r.chance(15) { frames } else { r.range(0, 5000) as usize };
        fit_len(&p, target as u64).unwrap();
        let after = std::fs::read(&p).unwrap();
        assert_eq!(wav_frames(&p).unwrap(), target as u64, "seed {seed}: {frames} -> {target} 帧数不对");
        assert_eq!(after.len(), start + target * block, "seed {seed}: 文件长度不对");
        let mut head = bytes[..start - 4].to_vec();
        head[4..8].copy_from_slice(&after[4..8]);
        assert_eq!(&after[..start - 4], &head[..], "seed {seed}: 头部其它字节被改了");
        assert_eq!(u32::from_le_bytes(after[start - 4..start].try_into().unwrap()) as usize, target * block, "seed {seed}: data 长度没改");
        assert_eq!(u32::from_le_bytes(after[4..8].try_into().unwrap()) as usize, after.len() - 8, "seed {seed}: RIFF 长度没改");
        let keep = frames.min(target) * block;
        assert_eq!(&after[start..start + keep], &bytes[start..start + keep], "seed {seed}: 原来的声音被动了");
        assert!(after[start + keep..].iter().all(|&v| v == 0), "seed {seed}: 补的不是静音");
        fit_len(&p, target as u64).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), after, "seed {seed}: 同一个目标做两遍结果不同");
    }
    let (bytes, _, start) = wav_bytes(&mut Rng::new(7), 500);
    let bad = [bytes[..start + 10].to_vec(), b"not a wav at all, just some text".to_vec(), bytes[..start - 8].to_vec(), vec![]];
    for (i, b) in bad.iter().enumerate() {
        let p = dir.join(format!("bad{i}.wav"));
        std::fs::write(&p, b).unwrap();
        assert!(fit_len(&p, 100).is_err(), "坏文件 {i} 没报错");
        assert_eq!(&std::fs::read(&p).unwrap(), b, "坏文件 {i} 报错了却被改了");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn thumb_files() -> usize {
    let prefix = format!("yx-thumbs-{}-", std::process::id());
    std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&prefix)).count()
}

#[test]
fn thumbs_roundtrip_and_cleanup_then_template_follow_tracks_translation() {
    let before = thumb_files();
    for seed in 1..=200u64 {
        let mut r = Rng::new(seed);
        let (tw, th) = (r.range(1, 12) as usize, r.range(1, 12) as usize);
        let (sx, sy) = (r.range(1, 5) as usize, r.range(1, 5) as usize);
        let (bw, bh) = (tw * sx, th * sy);
        let mut t = Thumbs::new(tw, th).unwrap();
        let mut want: Vec<Vec<u8>> = vec![];
        for _ in 0..r.range(1, 6) {
            let mut bgr = vec![0u8; bw * bh * 3];
            let mut g = vec![0u8; tw * th];
            for by in 0..th {
                for bxx in 0..tw {
                    let c = [r.range(0, 255) as u8, r.range(0, 255) as u8, r.range(0, 255) as u8];
                    g[by * tw + bxx] = ((c[0] as u32 * 29 + c[1] as u32 * 150 + c[2] as u32 * 77) >> 8) as u8;
                    for j in 0..sy {
                        for i in 0..sx {
                            bgr[((by * sy + j) * bw + bxx * sx + i) * 3..][..3].copy_from_slice(&c);
                        }
                    }
                }
            }
            t.push_bgr(&bgr, bw, bh).unwrap();
            want.push(g);
        }
        assert_eq!(t.n, want.len(), "seed {seed}: 存了几帧");
        for _ in 0..8 {
            let k = r.range(0, want.len() as i64 - 1) as usize;
            assert_eq!(t.get(k).unwrap(), want[k], "seed {seed}: 第 {k} 帧取出来不是存进去的 {tw}x{th} 缩 {sx}x{sy}");
        }
        assert!(t.get(want.len() + 3).is_err(), "seed {seed}: 取不存在的帧应报错");
    }
    assert_eq!(thumb_files(), before, "丢掉小灰度图以后临时文件没删干净");

    let (w, h) = (160usize, 120usize);
    let mut tracked = 0;
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let (pw, ph) = (r.range(12, 24) as usize, r.range(12, 24) as usize);
        let (vx, vy) = (r.range(-3, 3), r.range(-3, 3));
        let frames = r.range(4, 8) as usize;
        let margin = 3 * frames as i64 + 2;
        let (x0, y0) = (r.range(margin, w as i64 - pw as i64 - margin), r.range(margin, h as i64 - ph as i64 - margin));
        let tex: Vec<u8> = (0..pw * ph).map(|_| r.range(20, 235) as u8).collect();
        let mut th_ = Thumbs::new(w, h).unwrap();
        for k in 0..frames as i64 {
            let mut bgr = vec![60u8; w * h * 3];
            let (ox, oy) = ((x0 + vx * k) as usize, (y0 + vy * k) as usize);
            for j in 0..ph {
                for i in 0..pw {
                    bgr[((oy + j) * w + ox + i) * 3..][..3].fill(tex[j * pw + i]);
                }
            }
            th_.push_bgr(&bgr, w, h).unwrap();
        }
        let at = |k: i64| bx((x0 + vx * k) as f64 / w as f64, (y0 + vy * k) as f64 / h as f64, pw as f64 / w as f64, ph as f64 / h as f64, 0.9);
        let fwd = follow(&mut th_, 0, at(0), 1, frames - 1, 0, frames, 0.5, 2).unwrap();
        assert_eq!(fwd[0], Some(at(0)), "seed {seed}: 起点框没原样放在第 0 个");
        assert_eq!(fwd.len(), frames, "seed {seed}: 一路都对得上却中途停了或超范围 {} / {frames}", fwd.len());
        for (n, f) in fwd.iter().enumerate().skip(1) {
            let f = f.unwrap();
            let (ex, ey) = ((x0 + vx * n as i64) as f64, (y0 + vy * n as i64) as f64);
            assert!((f.x * w as f64 - ex).abs() <= 1.0 && (f.y * h as f64 - ey).abs() <= 1.0, "seed {seed}: 往后第 {n} 帧跟偏了 got=({}, {}) want=({ex}, {ey}) v=({vx},{vy}) size={pw}x{ph}", f.x * w as f64, f.y * h as f64);
            assert!(f.conf > 0.9 && f.conf <= 1.0 + 1e-6, "seed {seed}: 完全一样的花纹，像度应接近 1：{}", f.conf);
            tracked += 1;
        }
        let last = frames - 1;
        let max_n = r.range(0, last as i64) as usize;
        let back = follow(&mut th_, last, at(last as i64), -1, max_n, 0, frames, 0.5, 2).unwrap();
        assert_eq!(back.len(), max_n + 1, "seed {seed}: 往前该跟 {max_n} 帧，实际 {}", back.len() - 1);
        for (n, f) in back.iter().enumerate().skip(1) {
            let f = f.unwrap();
            let (ex, ey) = ((x0 + vx * (last - n) as i64) as f64, (y0 + vy * (last - n) as i64) as f64);
            assert!((f.x * w as f64 - ex).abs() <= 1.0 && (f.y * h as f64 - ey).abs() <= 1.0, "seed {seed}: 往前第 {n} 帧跟偏了");
        }
        let mid = last / 2;
        let (lo, hi) = (r.range(0, mid as i64) as usize, r.range(mid as i64 + 1, frames as i64) as usize);
        let clipped = follow(&mut th_, mid, at(mid as i64), 1, 50, lo, hi, 0.5, 2).unwrap();
        assert!(clipped.len() <= hi - mid, "seed {seed}: 跟出了 hi={hi} 之外 len={}", clipped.len());
    }
    assert!(tracked > 500, "有效的跟踪太少 {tracked}");
    assert_eq!(thumb_files(), before, "跟踪测试后临时文件没删干净");
}

#[test]
fn merged_output_has_no_pair_that_would_merge_again() {
    let (a, b, c) = (bx(0.45, 0.35, 0.075, 0.05, 0.8), bx(0.45, 0.35, 0.05, 0.1, 0.4), bx(0.45, 0.40, 0.05, 0.05, 0.9));
    let m = merged(&[a, b, c]);
    assert!(m.len() == 1, "最小反例：三个框并完应只剩一个，实际 {m:?}");
    for seed in 1..=8000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(2, 6) as usize;
        let list: Vec<FaceBox> = (0..n).map(|_| bx(r.f(0.3, 0.6), r.f(0.3, 0.6), r.f(0.05, 0.2), r.f(0.05, 0.2), r.f(0.3, 1.0))).collect();
        let m = merged(&list);
        for i in 0..m.len() {
            for j in i + 1..m.len() {
                assert!(iou(&m[i], &m[j]) <= 0.35, "seed {seed}: 输出里 {i} 和 {j} 号框 iou={} 仍可并 in={list:?} out={m:?}", iou(&m[i], &m[j]));
            }
        }
    }
}
