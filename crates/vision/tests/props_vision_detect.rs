use yunxin_vision::face::track::iou;
use yunxin_vision::face::{FaceBox, FaceDetector, SURE, Watch, faces_in, faces_quick};
use yunxin_vision::Result;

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
}

const W: usize = 320;
const H: usize = 180;
const AGAIN: usize = 640;

fn bx(x: f64, y: f64, w: f64, h: f64, conf: f64) -> FaceBox {
    FaceBox { x, y, w, h, conf }
}
fn rect_box(q: [usize; 4]) -> FaceBox {
    bx(q[0] as f64 / W as f64, q[1] as f64 / H as f64, (q[2] - q[0]) as f64 / W as f64, (q[3] - q[1]) as f64 / H as f64, 1.0)
}
fn canvas(block: Option<[usize; 4]>) -> Vec<u8> {
    let mut px: Vec<u8> = (0..W * H).flat_map(|_| [90u8, 90, 90, 255]).collect();
    if let Some(q) = block {
        for y in q[1]..q[3] {
            for x in q[0]..q[2] {
                px[(y * W + x) * 4..][..4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
    }
    px
}
fn shuffled<T: Clone>(r: &mut Rng, v: &[T]) -> Vec<T> {
    let mut v = v.to_vec();
    for i in (1..v.len()).rev() {
        v.swap(i, (r.next() % (i as u64 + 1)) as usize);
    }
    v
}

fn red_box(bgr: &[u8], w: usize, h: usize, min_frac: f64) -> Option<FaceBox> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, p) in bgr.chunks_exact(3).enumerate() {
        if p[2] > 150 && p[1] < 100 && p[0] < 100 {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x1 == 0 || x0 == 0 || y0 == 0 || x1 == w || y1 == h || ((x1 - x0) as f64 / w as f64) < min_frac {
        return None;
    }
    Some(bx(x0 as f64 / w as f64, y0 as f64 / h as f64, (x1 - x0) as f64 / w as f64, (y1 - y0) as f64 / h as f64, 0.9))
}

#[derive(Clone, Default)]
struct World {
    cands: Vec<FaceBox>,
    strong: Vec<FaceBox>,
    min_frac: f64,
    zoom: bool,
    far: usize,
    near: usize,
}
impl FaceDetector for World {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _: bool) -> Result<Vec<FaceBox>> {
        if (w, h) == (W, H) {
            Ok(self.strong.clone())
        } else {
            Ok(red_box(bgr, w, h, 0.0).into_iter().collect())
        }
    }
    fn detect_turned(&mut self, bgr: &[u8], w: usize, h: usize) -> Result<Vec<FaceBox>> {
        if w == AGAIN {
            self.near += 1;
            Ok(red_box(bgr, w, h, self.min_frac).into_iter().collect())
        } else {
            self.far += 1;
            Ok(self.cands.clone())
        }
    }
    fn zooms(&self) -> bool {
        self.zoom
    }
}

fn see_once(world: &mut World, block: Option<[usize; 4]>) -> Vec<FaceBox> {
    let mut watch = Watch::new(W, H, &*world);
    watch.faces(&canvas(block), world).unwrap()
}

fn rand_block(r: &mut Rng, lo: i64, hi: i64) -> [usize; 4] {
    let (bw, bh) = (r.range(lo, hi) as usize, r.range(lo, hi) as usize);
    let (x, y) = (r.range(3, (W - bw - 3) as i64) as usize, r.range(3, (H - bh - 3) as i64) as usize);
    [x, y, x + bw, y + bh]
}
fn rand_cand(r: &mut Rng) -> FaceBox {
    let (w, h) = (r.f(0.05, 0.3), r.f(0.08, 0.4));
    bx(r.f(0.0, 1.0 - w), r.f(0.0, 1.0 - h), w, h, r.f(0.5, 0.99))
}

#[test]
fn turned_boxes_with_no_evidence_are_dropped_and_every_frame_gets_a_turned_look() {
    for seed in 1..=20u64 {
        let mut r = Rng::new(seed);
        let mut world = World { cands: (0..r.range(1, 4)).map(|_| rand_cand(&mut r)).collect(), ..Default::default() };
        let mut watch = Watch::new(W, H, &world);
        let frames = r.range(1, 3) as usize;
        for k in 0..frames {
            let img = canvas(None);
            let got = watch.faces(&img, &mut world).unwrap();
            assert!(got.is_empty(), "seed {seed}: 画面上没有任何东西，却认出了脸 {got:?} cands={:?}", world.cands);
            assert_eq!(world.far, k + 1, "seed {seed}: 第 {k} 帧没有整幅转过来看（共看了 {} 次）", world.far);
        }
    }
}

#[test]
fn a_turned_box_with_real_evidence_is_kept_and_far_away_boxes_are_not() {
    for seed in 1..=40u64 {
        let mut r = Rng::new(seed);
        let left = r.chance(50);
        let size = r.range(18, 60);
        let block = {
            let (x, y) = (if left { r.range(3, 120) } else { r.range(200, 250) } as usize, r.range(3, 110) as usize);
            [x, y, x + size as usize, y + size as usize + r.range(0, 8) as usize]
        };
        let truth = rect_box(block);
        let jitter = |r: &mut Rng, v: f64, span: f64| v + r.f(-0.08, 0.08) * span;
        let main = bx(jitter(&mut r, truth.x, truth.w), jitter(&mut r, truth.y, truth.h), truth.w * r.f(0.9, 1.1), truth.h * r.f(0.9, 1.1), r.f(0.62, 0.9));
        let mut cands = vec![main];
        for _ in 0..r.range(0, 2) {
            let (w, h) = (r.f(0.05, 0.2), r.f(0.08, 0.3));
            let x = if left { r.f(0.62, 1.0 - w) } else { r.f(0.0, 0.3 - w.min(0.29)) };
            cands.push(bx(x, r.f(0.0, 1.0 - h), w, h, r.f(0.5, 0.99)));
        }
        let mut world = World { cands: shuffled(&mut r, &cands), ..Default::default() };
        let got = see_once(&mut world, Some(block));
        assert!(iou(&main, &truth) > 0.5, "seed {seed}: 造的框跟真脸对不上，测试自己有问题");
        assert_eq!(got.len(), 1, "seed {seed}: 应当只剩有证据的那个框 got={got:?} block={block:?} cands={cands:?}");
        assert!(iou(&got[0], &truth) > 0.5 && got[0].conf >= SURE, "seed {seed}: 留下的框不对 {:?} 真脸 {truth:?}", got[0]);
    }
}

#[test]
fn a_strong_box_is_judged_first_so_weaker_boxes_around_it_cannot_veto_it() {
    for seed in 1..=50u64 {
        let mut r = Rng::new(seed);
        let size = r.range(44, 60) as usize;
        let (x, y) = (r.range(3, (W - size - 3) as i64) as usize, r.range(3, (H - size - 3) as i64) as usize);
        let block = [x, y, x + size, y + size];
        let truth = rect_box(block);
        let strong = FaceBox { conf: 0.83, ..truth };
        let mut cands = vec![strong];
        for i in 0..r.range(1, 3) {
            let s = r.f(1.15, 1.35);
            let (w, h) = (truth.w * s, truth.h * s);
            cands.push(bx(truth.x + truth.w / 2.0 - w / 2.0, truth.y + truth.h / 2.0 - h / 2.0, w, h, 0.55 + 0.05 * i as f64 + r.f(0.0, 0.01)));
        }
        let mut world = World { cands: shuffled(&mut r, &cands), min_frac: 0.6, ..Default::default() };
        let got = see_once(&mut world, Some(block));
        assert!(got.iter().any(|b| iou(b, &truth) > 0.9 && b.conf >= SURE), "seed {seed}: 分高的框被旁边分低的框连累没认出来 got={got:?} cands(顺序)={:?} block={block:?}", world.cands);
    }
}

fn evidence(c: &FaceBox, block: Option<[usize; 4]>) -> Option<bool> {
    let Some(q) = block else { return Some(false) };
    let truth = rect_box(q);
    let overlap = iou(&truth, c);
    if (overlap - 0.3).abs() < 0.05 {
        return None;
    }
    let mut seen = false;
    let mut last = 0.0;
    for room in [1.9, 1.5] {
        let side = ((c.w * W as f64).max(c.h * H as f64) * room).clamp(64.0, 180.0);
        if side == last {
            break;
        }
        last = side;
        let corner = |m: f64, len: usize| (m - side / 2.0).clamp(0.0, len as f64 - side);
        let (x0, y0) = (corner((c.x + c.w / 2.0) * W as f64, W), corner((c.y + c.h / 2.0) * H as f64, H));
        let edges = [(q[0] as f64 - x0), (x0 + side - q[2] as f64), (q[1] as f64 - y0), (y0 + side - q[3] as f64)];
        if edges.iter().any(|e| e.abs() < 2.0) {
            return None;
        }
        if edges.iter().all(|&e| e > 0.0) && overlap > 0.3 {
            seen = true;
            break;
        }
    }
    Some(seen)
}

fn model(cands: &[FaceBox], block: Option<[usize; 4]>) -> Option<Vec<FaceBox>> {
    let mut sorted = cands.to_vec();
    sorted.sort_by(|a, b| b.conf.total_cmp(&a.conf));
    let mut looked: Vec<(FaceBox, bool)> = vec![];
    let mut kept = vec![];
    for b in sorted {
        let verdict = if let Some(l) = looked.iter().find(|l| iou(&l.0, &b) > 0.5) {
            l.1
        } else {
            let v = evidence(&b, block)?;
            looked.push((b, v));
            v
        };
        if verdict {
            kept.push(b);
        }
    }
    Some(kept)
}

#[test]
fn turned_verdicts_follow_the_borrow_only_from_rechecked_boxes_model() {
    let (mut checked, mut dropped_by_borrow) = (0, 0);
    for seed in 1..=80u64 {
        let mut r = Rng::new(seed);
        let n = r.range(3, 4) as usize;
        let (cx, cy) = (r.range(80, 240) as f64, r.range(60, 120) as f64);
        let mut cands = vec![];
        for i in 0..n {
            let (w, h) = (r.f(48.0, 72.0), r.f(48.0, 72.0));
            let (x, y) = ((cx + r.f(-16.0, 16.0) - w / 2.0).clamp(1.0, W as f64 - w - 1.0), (cy + r.f(-12.0, 12.0) - h / 2.0).clamp(1.0, H as f64 - h - 1.0));
            cands.push(bx(x / W as f64, y / H as f64, w / W as f64, h / H as f64, 0.62 + 0.03 * i as f64 + r.f(0.0, 0.01)));
        }
        let block = if r.chance(85) { Some(rand_block(&mut r, 12, 44)) } else { None };
        let block = block.map(|q| {
            let (dx, dy) = (cx as i64 - (q[0] + q[2]) as i64 / 2 + r.range(-35, 35), cy as i64 - (q[1] + q[3]) as i64 / 2 + r.range(-25, 25));
            let mv = |v: usize, d: i64, hi: usize| (v as i64 + d).clamp(3, hi as i64 - 3) as usize;
            let (bw, bh) = (q[2] - q[0], q[3] - q[1]);
            let (x, y) = (mv(q[0], dx, W - bw), mv(q[1], dy, H - bh));
            [x, y, x + bw, y + bh]
        });
        let Some(want) = model(&cands, block) else { continue };
        checked += 1;
        let mut world = World { cands: shuffled(&mut r, &cands), ..Default::default() };
        let got = see_once(&mut world, block);
        let key = |l: &[FaceBox]| {
            let mut v: Vec<(i64, i64)> = l.iter().map(|b| ((b.x * 1e6).round() as i64, (b.y * 1e6).round() as i64)).collect();
            v.sort_unstable();
            v
        };
        assert_eq!(key(&got), key(&want), "seed {seed}: 留下的框跟「只照搬真近看过的」模型对不上\n候选={cands:?}\n真脸块={block:?}\n实得={got:?}\n应得={want:?}");
        if want.len() < cands.len() && block.is_some() && cands.iter().any(|c| evidence(c, block) == Some(true)) {
            dropped_by_borrow += 1;
        }
    }
    assert!(checked > 40, "有效用例太少：{checked}");
    assert!(dropped_by_borrow > 2, "造出的用例里没碰到「有证据却被照搬判掉」的情况：{dropped_by_borrow}");
}

#[test]
fn three_chained_boxes_do_not_pass_a_not_a_face_verdict_along_the_chain() {
    let boxes: Vec<FaceBox> = (0..3).map(|i| bx(0.2 + 0.06 * i as f64, 0.3, 0.2, 0.3, 0.82 - 0.01 * i as f64)).collect();
    let mut world = World { cands: boxes.clone(), ..Default::default() };
    let got = see_once(&mut world, Some([114, 61, 154, 101]));
    let xs: Vec<f64> = got.iter().map(|b| (b.x * 100.0).round() / 100.0).collect();
    assert_eq!(xs, vec![0.32], "只有第三个框自己近看认出来：{got:?}");
    assert_eq!(world.near, 3, "第一个两种大小都没认出、第三个第一种就认出，中间那个照搬第一个的判法不再看");
}

#[test]
fn spots_the_front_face_already_sees_are_not_looked_at_again_and_keep_their_own_score() {
    for seed in 1..=25u64 {
        let mut r = Rng::new(seed);
        let face = bx(r.f(0.1, 0.5), r.f(0.1, 0.5), r.f(0.1, 0.3), r.f(0.1, 0.3), 0.9);
        let twin = FaceBox { x: face.x + face.w * r.f(-0.1, 0.1), y: face.y + face.h * r.f(-0.1, 0.1), conf: r.f(0.3, 0.55), ..face };
        let mut world = World { cands: vec![twin], strong: vec![face], ..Default::default() };
        let got = see_once(&mut world, None);
        assert_eq!(world.near, 0, "seed {seed}: 正脸认得出的地方还去近看了");
        assert!(got.contains(&face), "seed {seed}: 正脸丢了 {got:?}");
        let again = bx(r.f(0.55, 0.8), r.f(0.5, 0.8), 0.1, 0.1, 0.9);
        let mut world = World { cands: vec![twin, again], strong: vec![face], ..Default::default() };
        let got = see_once(&mut world, None);
        assert_eq!(world.near, 1, "seed {seed}: 旁边别处的框应当自己近看一次");
        assert!(!got.iter().any(|b| iou(b, &again) > 0.5), "seed {seed}: 旁边没证据的框不该留下 {got:?}");
    }
}

#[test]
fn faces_in_and_faces_quick_return_the_detector_boxes_unchanged_for_any_image_size() {
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let (w, h) = if seed % 20 == 0 { (r.range(1300, 2200) as usize, r.range(700, 1300) as usize) } else { (r.range(1, 700) as usize, r.range(1, 500) as usize) };
        let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        let strong: Vec<FaceBox> = (0..r.range(0, 3)).map(|_| bx(r.f(0.0, 0.8), r.f(0.0, 0.8), r.f(0.05, 0.2), r.f(0.05, 0.2), r.f(0.3, 1.0))).collect();
        let want: Vec<FaceBox> = strong.iter().copied().filter(|b| b.conf >= SURE).collect();
        let (lw, lh) = yunxin_vision::face::look_size(w as u32, h as u32);
        let mut det = Fixed { boxes: strong.clone(), look: (lw, lh) };
        assert_eq!(faces_in(&rgba, w, h, &mut det).unwrap(), want, "seed {seed}: {w}x{h} faces_in 坐标变了");
        assert_eq!(faces_quick(&rgba, w, h, &mut det).unwrap(), want, "seed {seed}: {w}x{h} faces_quick 坐标变了");
    }
    let mut det = Fixed { boxes: vec![], look: (4, 4) };
    for (w, h, len) in [(0usize, 4usize, 16usize), (4, 0, 16), (4, 4, 63), (10, 10, 0)] {
        assert!(faces_in(&vec![0u8; len], w, h, &mut det).is_err(), "{w}x{h} len={len} 应报错");
        assert!(faces_quick(&vec![0u8; len], w, h, &mut det).is_err(), "{w}x{h} len={len} 应报错");
    }
}

struct Fixed {
    boxes: Vec<FaceBox>,
    look: (usize, usize),
}
impl FaceDetector for Fixed {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _: bool) -> Result<Vec<FaceBox>> {
        assert_eq!((w, h), self.look, "给找脸的画面大小不是 look_size");
        assert_eq!(bgr.len(), w * h * 3);
        Ok(self.boxes.clone())
    }
}

#[test]
fn zoomed_quarter_looks_map_boxes_back_to_the_whole_frame_and_keep_looking_every_frame() {
    let mut used = 0;
    for seed in 1..=60u64 {
        let mut r = Rng::new(seed);
        let size = r.range(10, 26) as usize;
        let block = {
            let (x, y) = (r.range(4, (W - size - 4) as i64) as usize, r.range(4, (H - size - 4) as i64) as usize);
            [x, y, x + size, y + size]
        };
        let (cw, ch) = (W * 3 / 5, H * 3 / 5);
        let inside = |x0: usize, y0: usize| block[0] >= x0 + 3 && block[2] + 3 <= x0 + cw && block[1] >= y0 + 3 && block[3] + 3 <= y0 + ch;
        let tiles = [(0, 0), (W - cw, 0), (0, H - ch), (W - cw, H - ch)];
        if !tiles.iter().any(|&(x, y)| inside(x, y)) {
            continue;
        }
        used += 1;
        let truth = rect_box(block);
        let mut world = World { zoom: true, ..Default::default() };
        let mut watch = Watch::new(W, H, &world);
        for k in 0..r.range(2, 8) {
            let got = watch.faces(&canvas(Some(block)), &mut world).unwrap();
            assert!(!got.is_empty(), "seed {seed}: 第 {k} 帧很小的脸没认出来（放大看应一帧不漏） block={block:?}");
            assert!(got.iter().any(|b| iou(b, &truth) > 0.8), "seed {seed}: 第 {k} 帧放大看到的框换回整幅画面后位置不对 got={got:?} truth={truth:?}");
            assert!(got.iter().all(|b| iou(b, &truth) > 0.8), "seed {seed}: 冒出了别处的框 {got:?}");
        }
    }
    assert!(used > 30, "有效用例太少 {used}");
}
