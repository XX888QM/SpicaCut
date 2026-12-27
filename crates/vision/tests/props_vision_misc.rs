use yunxin_vision::ffmpeg::Facts;
use yunxin_vision::interp::{self, Smooth};
use yunxin_vision::matte::{steady3, work_size};
use yunxin_vision::steady::{Fix, Level, Move, SteadyPath, probe_size, steady_filter, steady_path};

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

#[test]
fn work_size_is_a_multiple_of_32_inside_the_limits_and_keeps_the_aspect() {
    for seed in 1..=20000u64 {
        let mut r = Rng::new(seed);
        let (w, h) = (r.range(0, 8000) as u32, r.range(0, 8000) as u32);
        let (mw, mh) = work_size(w, h);
        assert!(mw % 32 == 0 && mh % 32 == 0 && mw >= 32 && mh >= 32, "{w}x{h} -> {mw}x{mh}");
        assert!(mw.min(mh) <= 512 && mw.max(mh) <= 1024, "{w}x{h} -> {mw}x{mh} 超出短边 512、长边 1024");
        let (fw, fh) = (w.max(1) as f64, h.max(1) as f64);
        let s = (512.0 / fw.min(fh)).min(1024.0 / fw.max(fh));
        assert!((mw as f64 - fw * s).abs() <= 16.0 + 1e-9 || mw == 32, "{w}x{h} -> {mw}: 宽度偏离缩放结果超过半格");
        assert!((mh as f64 - fh * s).abs() <= 16.0 + 1e-9 || mh == 32, "{w}x{h} -> {mh}: 高度偏离缩放结果超过半格");
    }
    for (w, h) in [(u32::MAX, 1), (1, u32::MAX), (u32::MAX, u32::MAX)] {
        let (mw, mh) = work_size(w, h);
        assert!(mw % 32 == 0 && mh % 32 == 0 && mw.max(mh) <= 1024, "{w}x{h} -> {mw}x{mh}");
    }
}

#[test]
fn flicker_removal_stays_between_the_three_frames_and_leaves_still_pixels_alone() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 40) as usize;
        let mk = |r: &mut Rng| (0..n).map(|_| r.range(0, 255) as u8).collect::<Vec<u8>>();
        let (a, b, c) = (mk(&mut r), mk(&mut r), mk(&mut r));
        let out = steady3(&a, &b, &c);
        assert_eq!(out.len(), n);
        for i in 0..n {
            let (lo, hi) = (a[i].min(b[i]).min(c[i]), a[i].max(b[i]).max(c[i]));
            assert!(out[i] >= lo && out[i] <= hi, "seed {seed}: 像素 {i} 的 {} 超出三帧范围 ({},{},{})", out[i], a[i], b[i], c[i]);
        }
        assert_eq!(steady3(&b, &b, &b), b, "seed {seed}: 三帧一样应原样");
        let spike: Vec<u8> = b.iter().map(|v| v.saturating_add(120)).collect();
        let out = steady3(&b, &spike, &b);
        assert!(out.iter().zip(&b).zip(&spike).all(|((o, x), s)| o == x || o == s || (*s as i16 - *x as i16).abs() <= 40), "seed {seed}: 单独一帧跳出去的闪没被压掉");
    }
}

#[test]
fn target_rate_is_capped_never_below_the_source_rate_and_grows_as_speed_drops() {
    for seed in 1..=5000u64 {
        let mut r = Rng::new(seed);
        let fps = r.f(1.0, 120.0);
        let (s1, s2) = (r.f(0.0, 3.0), r.f(0.0, 3.0));
        let (lo, hi) = (s1.min(s2), s1.max(s2));
        let (slow, fast) = (interp::target_rate(fps, lo), interp::target_rate(fps, hi));
        assert!(slow <= 240.0 && fast <= 240.0, "seed {seed}: 超过 240");
        assert!(slow >= fast, "seed {seed}: 慢的反而补得少 fps={fps} speed {lo} -> {slow}, {hi} -> {fast}");
        assert!(fast >= fps.round().min(240.0) - 1e-9, "seed {seed}: 补帧后每秒张数 {fast} 比原来 {fps} 还少");
        assert_eq!(interp::target_rate(fps, 1.0), fps.round().min(240.0));
    }
    let f = Facts { w: 640, h: 360, rate: "30/1".into(), fps: 30.0 };
    for mode in [Smooth::Blend, Smooth::Flow] {
        let s = interp::filter(&f, mode, 120.0);
        assert!(s.contains("minterpolate=fps=120") && s.contains("fps=fps=30/1:start_time=0"), "{s}");
    }
}

fn need(w: f64, h: f64, x: f64, y: f64, a: f64) -> f64 {
    let (c, s) = (a.cos().abs(), a.sin().abs());
    ((w * c + h * s) / (w - 2.0 * x.abs()).max(1.0)).max((w * s + h * c) / (h - 2.0 * y.abs()).max(1.0))
}

#[test]
fn steady_path_never_asks_for_more_zoom_than_it_announces_and_keeps_every_number_finite() {
    for seed in 1..=1200u64 {
        let mut r = Rng::new(seed);
        let n = r.range(0, 150) as usize;
        let level = *[Level::Least, Level::Normal, Level::Most].get(r.range(0, 2) as usize).unwrap();
        let (w, h) = (r.range(20, 480) as usize, r.range(20, 270) as usize);
        let fps = *[24.0, 25.0, 30.0, 60.0].get(r.range(0, 3) as usize).unwrap();
        let shake = r.f(0.0, 12.0);
        let moves: Vec<Move> = (0..n).map(|k| Move { dx: r.f(-shake, shake), dy: r.f(-shake, shake), a: r.f(-0.04, 0.04) * shake / 12.0, cut: k > 0 && r.chance(4) }).collect();
        let p = steady_path(&moves, w, h, fps, level);
        let ctx = format!("seed {seed}: n={n} {w}x{h} fps={fps} {level:?} shake={shake:.2}");
        assert_eq!(p.fix.len(), n, "{ctx}: 每帧一个补法");
        let (_, most) = level.params();
        assert!(p.zoom >= 1.01 - 1e-12 && p.zoom <= most.max(1.01) + 1e-12, "{ctx}: 放大倍数 {} 超出 [1.01, {most}]", p.zoom);
        for (k, f) in p.fix.iter().enumerate() {
            assert!(f.x.is_finite() && f.y.is_finite() && f.a.is_finite(), "{ctx}: 第 {k} 帧不是有限数 {f:?}");
            let need_px = need(w as f64, h as f64, f.x * w as f64, f.y * h as f64, f.a);
            assert!(need_px <= p.zoom + 1e-6, "{ctx}: 第 {k} 帧补法 {f:?} 要放大 {need_px}，比整段放大 {} 还大，会露黑边", p.zoom);
            assert!(f.x.abs() <= 0.5 && f.y.abs() <= 0.5, "{ctx}: 第 {k} 帧偏移超出半个画面 {f:?}");
        }
        if n > 0 {
            let still = steady_path(&vec![Move::default(); n], w, h, fps, level);
            assert!(still.fix.iter().all(|f| f.x == 0.0 && f.y == 0.0 && f.a == 0.0), "{ctx}: 画面不动却要补");
            assert_eq!(still.zoom, 1.01, "{ctx}: 不动的画面放大倍数应是最小的 1.01");
        }
    }
    assert_eq!(steady_path(&[], 100, 60, 30.0, Level::Normal), SteadyPath { zoom: 1.01, fix: vec![] });
}

#[test]
fn steady_filter_has_one_section_per_120_frames_and_the_last_one_is_open_ended() {
    for n in [0usize, 1, 2, 119, 120, 121, 239, 240, 241, 500] {
        let mut r = Rng::new(n as u64 + 1);
        let path = SteadyPath { zoom: 1.0 + r.f(0.01, 0.25), fix: (0..n).map(|_| Fix { x: r.f(-0.05, 0.05), y: r.f(-0.05, 0.05), a: r.f(-0.05, 0.05) }).collect() };
        let s = steady_filter(&path, 1920, 1080);
        let sections = n.div_ceil(120);
        assert_eq!(s.matches("perspective=").count(), sections, "n={n}");
        assert_eq!(s.matches('(').count(), s.matches(')').count(), "n={n}: 括号不配对");
        assert_eq!(s.matches('\'').count() % 2, 0, "n={n}: 引号不成对");
        if n > 0 {
            assert!(s.contains(&format!("enable='gte(n,{})'", (sections - 1) * 120)), "n={n}: 最后一节应是开口的");
            assert_eq!(s.matches("between(n,").count(), sections - 1, "n={n}");
            assert!(!s.contains("NaN") && !s.contains("inf"), "n={n}");
        }
    }
}

#[test]
fn probe_size_is_even_and_long_side_is_360() {
    for seed in 1..=5000u64 {
        let mut r = Rng::new(seed);
        let f = Facts { w: r.range(2, 8000) as u32, h: r.range(2, 8000) as u32, rate: "30/1".into(), fps: 30.0 };
        let (w, h) = probe_size(&f);
        assert!(w % 2 == 0 && h % 2 == 0 && w >= 2 && h >= 2, "{}x{} -> {w}x{h}", f.w, f.h);
        assert!(w.max(h) <= 360, "{}x{} -> {w}x{h} 长边超过 360", f.w, f.h);
        let big = f.w.max(f.h) as f64;
        assert!(((f.w as f64 / big) - (w as f64 / w.max(h) as f64)).abs() < 0.02 + 2.0 / w.max(h) as f64, "{}x{} -> {w}x{h} 宽高比偏了", f.w, f.h);
    }
}

#[test]
fn layer_move_is_the_exact_inverse_of_the_documented_source_lookup() {
    for seed in 1..=5000u64 {
        let mut r = Rng::new(seed);
        let fix = Fix { x: r.f(-0.1, 0.1), y: r.f(-0.1, 0.1), a: r.f(-0.2, 0.2) };
        let (zoom, bw, bh) = (r.f(1.0, 1.3), r.f(100.0, 2000.0), r.f(100.0, 2000.0));
        let m = fix.layer_move(zoom, bw, bh);
        assert_eq!(m.scale, zoom);
        assert!((m.rotation + fix.a.to_degrees()).abs() < 1e-9, "seed {seed}: 旋转符号不对");
        let (u, v) = (r.f(-bw / 2.0, bw / 2.0), r.f(-bh / 2.0, bh / 2.0));
        let (c, s) = (fix.a.cos(), fix.a.sin());
        let (sx, sy) = (fix.x * bw + (c * u - s * v) / zoom, fix.y * bh + (s * u + c * v) / zoom);
        let th = m.rotation.to_radians();
        let (px, py) = (zoom * (th.cos() * sx - th.sin() * sy) + m.offset[0], zoom * (th.sin() * sx + th.cos() * sy) + m.offset[1]);
        assert!((px - u).abs() < 1e-6 && (py - v).abs() < 1e-6, "seed {seed}: 输出点 ({u},{v}) 经 layer_move 换回得 ({px},{py}) fix={fix:?} zoom={zoom}");
    }
}
