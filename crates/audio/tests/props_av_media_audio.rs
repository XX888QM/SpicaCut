
use yunxin_audio::beats::{self, Density, BEAT_RATE};
use yunxin_audio::decode;
use yunxin_audio::dsp::{db_to_gain, gain_to_db, limit, true_peaks};
use yunxin_audio::talk;
use yunxin_audio::{denoise, enhance, frames_of, loudness, us_of, Reporter, RATE};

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
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.f()
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

fn sound(r: &mut Rng, frames: usize, ch: usize, rate: u32, peak_db: f64) -> Vec<f32> {
    let tones: Vec<(f64, f64)> = (0..r.range(1, 3)).map(|_| (r.between(80.0, 3000.0), r.between(0.2, 1.0))).collect();
    let noise_amp = r.between(0.0, 0.5);
    let bursts: Vec<(usize, usize)> = (0..r.range(0, 4)).map(|_| (r.range(0, frames as i64) as usize, r.range(20, 400) as usize)).collect();
    let mut out = vec![0f32; frames * ch];
    let mut lp = vec![0f64; ch];
    for f in 0..frames {
        let t = f as f64 / rate as f64;
        for c in 0..ch {
            let mut v: f64 = tones.iter().map(|(fr, a)| a * (2.0 * std::f64::consts::PI * fr * t + c as f64).sin()).sum();
            let w = r.f() * 2.0 - 1.0;
            lp[c] = 0.95 * lp[c] + 0.05 * w;
            v += noise_amp * (lp[c] * 4.0 + 0.2 * w);
            if bursts.iter().any(|&(s, l)| f >= s && f < s + l) {
                v += 2.0 * (f as f64 * 0.9).sin();
            }
            out[f * ch + c] = v as f32;
        }
    }
    let mx = out.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-9);
    let g = (db_to_gain(peak_db) as f32) / mx;
    out.iter_mut().for_each(|v| *v *= g);
    out
}

fn finite(x: &[f32]) -> bool {
    x.iter().all(|v| v.is_finite())
}


#[test]
fn frames_and_us_roundtrip_exhaustive() {
    for rate in [8000u32, 11_025, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 192_000] {
        let mut prev = i64::MIN;
        for f in -200_000i64..=200_000 {
            let t = us_of(f, rate);
            assert_eq!(frames_of(t, rate), f, "rate {rate} frame {f} -> {t} us");
            assert_eq!(us_of(-f, rate), -t, "rate {rate} frame {f} 不对称");
            assert!(t >= prev, "rate {rate} frame {f} us_of 往回走了");
            prev = t;
        }
        let mut r = Rng::new(rate as u64);
        for _ in 0..20_000 {
            let t = r.range(-10_000_000_000, 10_000_000_000);
            let back = us_of(frames_of(t, rate), rate);
            assert!((back - t).abs() as f64 <= 0.5e6 / rate as f64 + 1.0, "rate {rate} t={t} -> {back}");
            assert_eq!(frames_of(-t, rate), -frames_of(t, rate), "rate {rate} t={t} 不对称");
        }
    }
    for t in [i64::MAX / 3, 1 << 61, -(1 << 61), (1 << 62) - 1_000_000, i64::MAX / 2] {
        let f = frames_of(t, 48_000);
        assert_eq!(frames_of(-t, 48_000), -f, "t={t}");
        assert_eq!(us_of(f, 48_000) / 1_000_000, t / 1_000_000, "t={t}");
    }
}


#[test]
fn loudness_follows_gain_and_ignores_polarity_and_channel_order() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed);
        let rate = r.pick(&[16_000u32, 22_050, 44_100, 48_000, 96_000]);
        let ch = r.range(1, 2) as usize;
        let frames = (r.between(0.5, 3.0) * rate as f64) as usize;
        let pk = r.between(-30.0, -6.0);
        let x = sound(&mut r, frames, ch, rate, pk);
        let base = loudness::measure(&x, ch as u16, rate);
        assert!(base.integrated.is_finite(), "seed {seed}");
        let g = r.between(-12.0, 6.0);
        let gl: Vec<f32> = x.iter().map(|v| v * db_to_gain(g) as f32).collect();
        let m = loudness::measure(&gl, ch as u16, rate);
        let ctx = format!("seed {seed}: rate={rate} ch={ch} frames={frames} g={g:.3} 原 {base:?} 后 {m:?}");
        assert!((m.integrated - base.integrated - g).abs() < 0.02, "{ctx} 响度没跟增益走");
        assert!((m.true_peak - base.true_peak - g).abs() < 0.05, "{ctx} 真峰值没跟增益走");
        let neg: Vec<f32> = x.iter().map(|v| -v).collect();
        let n = loudness::measure(&neg, ch as u16, rate);
        assert!((n.integrated - base.integrated).abs() < 0.01 && (n.true_peak - base.true_peak).abs() < 0.1, "{ctx} 反相后变了 {n:?}");
        if ch == 2 {
            let sw: Vec<f32> = x.chunks(2).flat_map(|f| [f[1], f[0]]).collect();
            let s = loudness::measure(&sw, 2, rate);
            assert!((s.integrated - base.integrated).abs() < 0.01, "{ctx} 左右对调后变了 {s:?}");
        }
    }
}

#[test]
fn mono_loudness_equals_its_dual_stereo() {
    for seed in 1..=250u64 {
        let mut r = Rng::new(seed ^ 0x5151);
        let rate = r.pick(&[16_000u32, 44_100, 48_000]);
        let frames = (r.between(0.5, 3.0) * rate as f64) as usize;
        let pk = r.between(-40.0, -3.0);
        let x = sound(&mut r, frames, 1, rate, pk);
        let st: Vec<f32> = x.iter().flat_map(|&v| [v, v]).collect();
        let (a, b) = (loudness::measure(&x, 1, rate), loudness::measure(&st, 2, rate));
        assert!((a.integrated - b.integrated).abs() < 0.01 && (a.true_peak - b.true_peak).abs() < 0.01, "seed {seed}: 单声道 {a:?} 立体声 {b:?}");
    }
}

#[test]
fn measure_of_silence_or_tiny_input_never_panics_or_nans() {
    for rate in [8000u32, 16_000, 22_050, 44_100, 48_000, 96_000, 192_000] {
        for ch in [1u16, 2] {
            for frames in (0..=40).chain([100, 399, 400, 401, 800]) {
                let x = vec![0f32; frames * ch as usize];
                let m = loudness::measure(&x, ch, rate);
                assert!(m.integrated == f64::NEG_INFINITY, "rate {rate} ch {ch} frames {frames}: {m:?}");
                assert!(m.true_peak.is_finite() && m.true_peak < -100.0 && !m.range.is_nan(), "rate {rate} ch {ch} frames {frames}: {m:?}");
            }
        }
    }
}


#[test]
fn true_peaks_dominate_samples_and_scale_linearly() {
    for seed in 1..=1500u64 {
        let mut r = Rng::new(seed);
        let ch = r.range(1, 3) as usize;
        let frames = r.pick(&[0usize, 1, 2, 15, 16, 17, 31, 32, 33, 64, 500, 3000]);
        let x: Vec<f32> = (0..frames * ch).map(|_| (r.f() * 2.0 - 1.0) as f32 * r.pick(&[1.0, 0.1, 3.0])).collect();
        let p = true_peaks(&x, ch as u16);
        assert_eq!(p.len(), frames, "seed {seed}");
        for f in 0..frames {
            let s = (0..ch).map(|c| x[f * ch + c].abs()).fold(0f32, f32::max);
            assert!(p[f] + 1e-6 >= s, "seed {seed} 帧 {f}：真峰值 {} 小于样本 {s}", p[f]);
        }
        let g = r.between(0.01, 8.0) as f32;
        let xg: Vec<f32> = x.iter().map(|v| v * g).collect();
        let pg = true_peaks(&xg, ch as u16);
        for f in 0..frames {
            assert!((pg[f] - p[f] * g).abs() <= 1e-4 * (p[f] * g).max(1e-3), "seed {seed} 帧 {f}：乘 {g} 后 {} 对 {}", pg[f], p[f] * g);
        }
    }
}

#[test]
fn limiter_holds_ceiling_and_never_amplifies() {
    for seed in 1..=600u64 {
        let mut r = Rng::new(seed ^ 0x1111);
        let rate = r.pick(&[16_000u32, 44_100, 48_000]);
        let ch = r.range(1, 2) as usize;
        let frames = r.range(1, 20_000) as usize;
        let ceiling = r.between(-12.0, 0.0);
        let pk = r.between(-30.0, 12.0);
        let x = sound(&mut r, frames, ch, rate, pk);
        let mut y = x.clone();
        let reduced = limit(&mut y, ch as u16, rate, ceiling);
        let ctx = format!("seed {seed}: rate={rate} ch={ch} frames={frames} ceiling={ceiling:.2} 压了 {reduced:.2}");
        assert_eq!(y.len(), x.len(), "{ctx}");
        assert!(reduced >= 0.0 && finite(&y), "{ctx}");
        assert!(x.iter().zip(&y).all(|(a, b)| b.abs() <= a.abs() + 1e-7 && a * b >= 0.0), "{ctx} 有样本变大或变号");
        let peak = true_peaks(&y, ch as u16).into_iter().fold(0f32, f32::max);
        assert!(gain_to_db(peak as f64) <= ceiling + 0.05, "{ctx} 压完真峰值 {:.3} dB", gain_to_db(peak as f64));
        let before = true_peaks(&x, ch as u16).into_iter().fold(0f32, f32::max);
        if gain_to_db(before as f64) <= ceiling {
            assert!(reduced == 0.0 && y == x, "{ctx} 本来就没超，不该动");
        }
    }
}


#[test]
fn normalize_hits_target_or_reports_why_and_holds_ceiling() {
    let (mut some, mut none) = (0, 0);
    for seed in 1..=250u64 {
        let mut r = Rng::new(seed ^ 0x2222);
        let rate = r.pick(&[44_100u32, 48_000]);
        let ch = r.range(1, 2) as usize;
        let frames = (r.between(1.0, 4.0) * rate as f64) as usize;
        let pk = r.between(-62.0, -2.0);
        let x = sound(&mut r, frames, ch, rate, pk);
        let (target, ceiling) = (r.between(-24.0, -9.0), r.between(-3.0, -0.5));
        let before = loudness::measure(&x, ch as u16, rate);
        let mut y = x.clone();
        let got = loudness::normalize(&mut y, ch as u16, rate, target, ceiling);
        let ctx = format!("seed {seed}: rate={rate} ch={ch} frames={frames} 目标 {target:.2} 天花板 {ceiling:.2} 原 {before:?} 结果 {got:?}");
        assert_eq!(y.len(), x.len(), "{ctx}");
        assert!(finite(&y), "{ctx}");
        match got {
            None => {
                none += 1;
                assert!(!before.integrated.is_finite() || before.integrated < -70.0, "{ctx} 有声音却返回了 None");
                assert!(y == x, "{ctx} None 却动了样本");
            }
            Some(n) => {
                some += 1;
                assert!(before.integrated.is_finite() && before.integrated >= -70.0, "{ctx}");
                assert!(n.after.true_peak <= ceiling + 0.05, "{ctx} 真峰值超了");
                let again = loudness::measure(&y, ch as u16, rate);
                assert!((again.integrated - n.after.integrated).abs() < 1e-6, "{ctx} after 跟再量的不一致 {again:?}");
                assert!(n.limited_db >= 0.0, "{ctx}");
                if n.limited_db == 0.0 {
                    assert!((n.after.integrated - target).abs() < 0.1, "{ctx} 没限幅却没到目标");
                }
            }
        }
    }
    assert!(some > 30 && none >= 1, "素材分布不对：Some {some} None {none}");
}


#[test]
fn denoise_keeps_length_is_finite_and_channels_are_independent() {
    let rep = Reporter::silent();
    for seed in 1..=150u64 {
        let mut r = Rng::new(seed ^ 0x3333);
        let ch = r.range(1, 3) as usize;
        let frames = r.pick(&[0usize, 1, 479, 480, 481, 960, 1000, 4800, 7777]) + r.range(0, 50) as usize;
        let pk = r.between(-30.0, -3.0);
        let x = sound(&mut r, frames, ch, RATE, pk);
        let s = r.pick(&[0.0, 0.3, 0.5, 1.0, 1.7, -0.4, 100.0]);
        let ctx = format!("seed {seed}: ch={ch} frames={frames} strength={s}");
        let y = denoise::denoise(&x, ch as u16, s, &rep).unwrap();
        assert_eq!(y.len(), x.len(), "{ctx}");
        assert!(finite(&y), "{ctx}");
        if s <= 0.0 {
            assert_eq!(y, x, "{ctx} 力度 0 该原样");
        }
        if s > 1.0 {
            assert_eq!(y, denoise::denoise(&x, ch as u16, 1.0, &rep).unwrap(), "{ctx} 超过 1 该等于 1");
        }
        if ch > 1 && s > 0.0 {
            for c in 0..ch {
                let one: Vec<f32> = x.chunks(ch).map(|f| f[c]).collect();
                let d = denoise::denoise(&one, 1, s, &rep).unwrap();
                assert!(y.chunks(ch).map(|f| f[c]).eq(d.iter().copied()), "{ctx} 第 {c} 路跟单独降不一样（声道串了）");
            }
        }
        let z = denoise::denoise(&vec![0f32; frames * ch], ch as u16, 1.0, &rep).unwrap();
        assert!(z.iter().all(|v| v.abs() < 1e-4), "{ctx} 静音进来不是静音");
    }
}

#[test]
fn denoise_strength_is_monotone_and_bounded() {
    let rep = Reporter::silent();
    for seed in 1..=6u64 {
        let mut r = Rng::new(seed ^ 0x4444);
        let n = 48_000 * 2;
        let mut b = [0f32; 3];
        let x: Vec<f32> = (0..n)
            .map(|_| {
                let w = (r.f() * 2.0 - 1.0) as f32;
                b[0] = 0.99765 * b[0] + w * 0.099046;
                b[1] = 0.963 * b[1] + w * 0.2965164;
                b[2] = 0.57 * b[2] + w * 1.0526913;
                (b[0] + b[1] + b[2] + w * 0.1848) * 0.02
            })
            .collect();
        let rms = |v: &[f32]| (v[24_000..].iter().map(|a| (*a as f64).powi(2)).sum::<f64>() / (v.len() - 24_000) as f64).sqrt();
        let levels: Vec<f64> = [0.0, 0.25, 0.5, 0.75, 1.0].iter().map(|&s| rms(&denoise::denoise(&x, 1, s, &rep).unwrap())).collect();
        assert!(levels.windows(2).all(|w| w[1] <= w[0] * 1.02), "seed {seed}: 力度越大反而越响 {levels:?}");
        let drop = gain_to_db(levels[0] / levels[4]);
        assert!(drop > 3.0 && drop <= denoise::MAX_REDUCTION_DB + 0.5, "seed {seed}: 力度 1 压了 {drop} dB");
    }
}

#[test]
fn denoise_cancelled_returns_error() {
    let rep = Reporter::silent();
    rep.cancel();
    let x = vec![0.1f32; 48_000 * 3];
    assert!(denoise::denoise(&x, 1, 1.0, &rep).is_err());
    assert!(enhance::enhance(&x, 1, RATE, 1.0, &rep).is_err());
}

#[test]
fn denoise_with_nan_strength_stays_finite() {
    let x: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
    let y = denoise::denoise(&x, 1, f64::NAN, &Reporter::silent()).unwrap();
    assert!(finite(&y), "力度 NaN 时输出有 NaN");
    assert_eq!(y, x);
}


#[test]
fn enhance_keeps_length_peak_and_loudness() {
    let rep = Reporter::silent();
    let mut checked_loud = 0;
    for seed in 1..=160u64 {
        let mut r = Rng::new(seed ^ 0x5555);
        let rate = r.pick(&[48_000u32, 48_000, 44_100, 16_000]);
        let ch = r.range(1, 2) as usize;
        let secs = r.pick(&[0.0, 0.001, 0.05, 0.3, 1.5, 2.0, 3.0]);
        let frames = (secs * rate as f64) as usize;
        let pk = r.between(-40.0, -1.0);
        let x = sound(&mut r, frames, ch, rate, pk);
        let a = r.pick(&[1.0, 0.5, 0.2, 1.7, -0.3]);
        let ctx = format!("seed {seed}: rate={rate} ch={ch} frames={frames} amount={a}");
        let y = enhance::enhance(&x, ch as u16, rate, a, &rep).unwrap();
        assert_eq!(y.len(), x.len(), "{ctx}");
        assert!(finite(&y), "{ctx}");
        if a <= 0.0 || x.is_empty() {
            assert_eq!(y, x, "{ctx} 该原样");
            continue;
        }
        let m = loudness::measure(&y, ch as u16, rate);
        assert!(m.true_peak <= enhance::CEILING_DB + 0.1, "{ctx} 真峰值 {:.3} 超过 −1 dBTP", m.true_peak);
        let before = loudness::measure(&x, ch as u16, rate);
        if secs >= 1.5 && before.integrated > -50.0 {
            checked_loud += 1;
            assert!((m.integrated - before.integrated).abs() < 1.0, "{ctx} 响度从 {:.2} 变成 {:.2}", before.integrated, m.integrated);
        }
    }
    assert!(checked_loud >= 8, "响度那条只验了 {checked_loud} 组");
}

#[test]
fn enhance_with_nan_amount_stays_finite() {
    let x: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
    let y = enhance::enhance(&x, 1, RATE, f64::NAN, &Reporter::silent()).unwrap();
    assert!(finite(&y), "力度 NaN 时输出有 NaN");
    assert_eq!(y, x);
}


fn drums(r: &mut Rng, bpm: f64, off: f64, seconds: f64) -> Vec<f32> {
    let rate = BEAT_RATE as f64;
    let p = 60.0 / bpm;
    (0..(seconds * rate) as usize)
        .map(|i| {
            let t = i as f64 / rate;
            let k = ((t - off) % p + p) % p;
            let h = ((t - off - p / 2.0) % p + p) % p;
            let mut v = 0.0;
            if t >= off {
                v += 0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp();
            }
            if t >= off + p / 2.0 {
                v += 0.25 * (r.f() * 2.0 - 1.0) * (-h * 70.0).exp();
            }
            v as f32
        })
        .collect()
}

fn check_beats_shape(b: &beats::Beats, secs: f64, ctx: &str) {
    assert!(b.beats.windows(2).all(|w| w[0] < w[1]), "{ctx} 拍点不是严格递增 {:?}", &b.beats[..b.beats.len().min(12)]);
    assert!(b.beats.iter().all(|&t| t >= 0 && (t as f64) / 1e6 <= secs + 0.2), "{ctx} 拍点跑出声音长度之外");
    assert!(b.strong < 4, "{ctx} strong={}", b.strong);
    assert!((0.0..=1.0).contains(&b.hits) && b.strength.is_finite() && b.strength <= 1.5 && b.strength >= -1.0, "{ctx} hits={} strength={}", b.hits, b.strength);
    if b.stable {
        assert!(b.beats.len() >= 8 && b.hits >= 0.6 && b.strength >= 0.3, "{ctx} stable 但条件不满足 {b:?}");
    }
    if !b.beats.is_empty() {
        assert!(b.bpm >= 55.0 && b.bpm <= 215.0, "{ctx} bpm={}", b.bpm);
        let per = 60.0 / b.bpm;
        for w in b.beats.windows(2) {
            let gap = (w[1] - w[0]) as f64 / 1e6 / per;
            assert!(gap > 0.4 && gap < 2.1, "{ctx} 相邻两拍间隔 {gap:.2} 个周期");
        }
    }
    assert_eq!(b.marks(Density::Every), b.beats, "{ctx}");
    let strong = b.marks(Density::Strong);
    let want: Vec<i64> = b.beats.iter().enumerate().filter(|(k, _)| k % 4 == b.strong).map(|(_, &t)| t).collect();
    assert_eq!(strong, want, "{ctx}");
    assert!(strong.len() <= b.beats.len().div_ceil(4), "{ctx}");
}

#[test]
fn beats_result_is_well_formed_for_any_input() {
    for seed in 1..=150u64 {
        let mut r = Rng::new(seed ^ 0x6666);
        let secs = r.pick(&[0.0, 0.01, 0.05, 1.0, 3.0, 4.5, 8.0, 12.0]);
        let n = (secs * BEAT_RATE as f64) as usize;
        let kind = r.range(0, 4);
        let x: Vec<f32> = match kind {
            0 => {
                let (bpm, off) = (r.between(70.0, 180.0), r.between(0.0, 0.6));
                drums(&mut r, bpm, off, secs)
            }
            1 => (0..n).map(|_| (r.f() * 2.0 - 1.0) as f32 * 0.2).collect(),
            2 => (0..n).map(|i| (i as f32 * 0.07).sin() * 0.3).collect(),
            3 => vec![0.0; n],
            _ => (0..n).map(|_| 0.4).collect(),
        };
        let hint = r.pick(&[0.0, 0.0, 100.0, 140.0]);
        let ctx = format!("seed {seed}: kind={kind} secs={secs} hint={hint}");
        let b = beats::find(&x, hint);
        assert_eq!(b, beats::find(&x, hint), "{ctx} 同一输入两次结果不同");
        check_beats_shape(&b, secs, &ctx);
        if hint > 0.0 && !b.beats.is_empty() {
            let k = BEAT_RATE as f64 / 128.0 * 60.0;
            let (lo, hi) = ((k / (hint * 1.08)).floor() - 0.5, (k / (hint / 1.08)).ceil() + 0.5);
            assert!(b.bpm >= k / hi - 0.06 && b.bpm <= k / lo + 0.06, "{ctx} 提示 {hint} 估成 {}（允许 {:.1}–{:.1}）", b.bpm, k / hi, k / lo);
        }
    }
    for n in (0..=3000).step_by(7) {
        let b = beats::find(&vec![0.3f32; n], 0.0);
        assert!(b.beats.is_empty() && !b.stable, "n={n}");
    }
}

#[test]
fn beats_finds_clean_drum_tempo() {
    for seed in 1..=40u64 {
        let mut r = Rng::new(seed ^ 0x7777);
        let (bpm, off) = (r.between(84.0, 140.0), r.between(0.0, 0.6));
        let x = drums(&mut r, bpm, off, 24.0);
        let b = beats::find(&x, 0.0);
        let ctx = format!("seed {seed}: bpm={bpm:.2} off={off:.3} -> {b:?}", b = (b.bpm, b.stable, b.beats.len()));
        assert!(b.stable, "{ctx}");
        assert!((b.bpm - bpm).abs() < 1.5, "{ctx}");
        let p = 60.0 / bpm;
        for t in b.beats.iter().map(|&t| t as f64 / 1e6) {
            let k = ((t - off) / p).round();
            assert!((t - (off + k * p)).abs() < 0.04, "{ctx} 拍点 {t:.3} 偏了");
        }
        let real = ((24.0 - off) / p) as i64;
        assert!((b.beats.len() as i64 - real).abs() <= 3, "{ctx} 拍数 {} 真实 {real}", b.beats.len());
    }
}


#[test]
fn talk_levels_and_measure_have_right_shape() {
    for seed in 1..=300u64 {
        let mut r = Rng::new(seed ^ 0x8888);
        let n = r.range(0, 20_000) as usize;
        let x: Vec<f32> = (0..n).map(|_| ((r.f() * 2.0 - 1.0) * r.between(0.001, 0.5)) as f32).collect();
        let l = talk::levels(&x);
        let m = talk::measure(&x);
        let ctx = format!("seed {seed}: n={n}");
        assert_eq!(l.len(), n / 160, "{ctx}");
        assert_eq!(m.len(), n / 160, "{ctx}");
        assert!(m.iter().all(|&v| (-60..=60).contains(&v)), "{ctx} measure 越界");
        let x2: Vec<f32> = x.iter().map(|v| v * 2.0).collect();
        for (a, b) in l.iter().zip(talk::levels(&x2)) {
            if *a > -100 {
                assert!((b as i32 - *a as i32 - 6).abs() <= 1, "{ctx} 乘 2 后 {a} -> {b}");
            }
        }
        assert!(talk::levels(&vec![0.0; n]).iter().all(|&v| v == -120), "{ctx}");
        assert!(talk::measure(&vec![0.0; n]).iter().all(|&v| v <= 0), "{ctx} 静音有“有声音”");
    }
    for k in 0..=60 {
        let a = 10f64.powf(-(k as f64) / 20.0);
        let l = talk::levels(&vec![a as f32; 1600]);
        assert!(l.iter().all(|&v| v as i64 == (-(k as f64)).round() as i64), "常数 {a:.5}（{k} dB）音量 {l:?}");
    }
    for k in 0..=58 {
        for f in [0.2f64, 0.4, 0.6, 0.8] {
            let db = -(k as f64) - f;
            let l = talk::levels(&vec![10f64.powf(db / 20.0) as f32; 1600]);
            let want = (db + 0.5).floor() as i64;
            assert!(l.iter().all(|&v| v as i64 == want), "常数 {db} dB 音量 {l:?}，应为 {want}");
        }
    }
}

#[test]
fn talk_quiet_matches_brute_force() {
    for seed in 1..=4000u64 {
        let mut r = Rng::new(seed ^ 0x9999);
        let len = r.range(0, 60) as usize;
        let m: Vec<i8> = (0..len).map(|_| if r.f() < 0.5 { r.range(-60, 0) as i8 } else { r.range(1, 60) as i8 }).collect();
        let (a, b) = (r.range(-300_000, 700_000), r.range(-300_000, 700_000));
        let min = r.pick(&[-5, 0, 10_000, 30_000, 100_000]);
        let got = talk::quiet(&m, a, b, min);
        let lo = ((a + 9_999).div_euclid(10_000)).max(0) as usize;
        let hi = (b.div_euclid(10_000)).max(0).min(len as i64) as usize;
        let mut want = Vec::new();
        let mut i = lo;
        while i < hi {
            if m[i] > 0 {
                i += 1;
                continue;
            }
            let s = i;
            while i < hi && m[i] <= 0 {
                i += 1;
            }
            if ((i - s) as i64) * 10_000 >= min {
                want.push((s as i64 * 10_000, i as i64 * 10_000));
            }
        }
        assert_eq!(got, want, "seed {seed}: a={a} b={b} min={min} m={m:?}");
        assert!(got.windows(2).all(|w| w[0].1 < w[1].0 || (w[0].1 == w[1].0 && false)), "seed {seed} 有相接或重叠的段");
    }
}


#[test]
fn decode_and_filter_keep_length_and_samples() {
    let dir = std::env::temp_dir().join(format!("yx-audio-props-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for seed in 1..=40u64 {
        let mut r = Rng::new(seed ^ 0xAAAA);
        let rate = r.pick(&[16_000u32, 22_050, 44_100, 48_000]);
        let ch = r.range(1, 2) as u16;
        let frames = r.pick(&[1usize, 2, 479, 480, 1000, 4410, 12_345, 48_000, 200, 3]) + r.range(0, 9) as usize;
        let x: Vec<f32> = (0..frames * ch as usize).map(|_| (r.f() * 1.8 - 0.9) as f32).collect();
        let p = dir.join(format!("s{seed}.wav"));
        decode::write_wav(&p, &x, ch, rate).unwrap();
        let ctx = format!("seed {seed}: rate={rate} ch={ch} frames={frames}");
        assert_eq!(decode::decode(&p, rate, ch).unwrap(), x, "{ctx} 原样读回");
        let other = 3 - ch;
        let y = decode::decode(&p, rate, other).unwrap();
        assert_eq!(y.len(), frames * other as usize, "{ctx} 换声道后长度");
        assert_eq!(decode::filter(&x, ch, rate, "anull").unwrap(), x, "{ctx} anull");
        let v = decode::filter(&x, ch, rate, "volume=0.5").unwrap();
        assert!(v.len() == x.len() && v.iter().zip(&x).all(|(a, b)| (a - b * 0.5).abs() < 1e-6), "{ctx} volume");
        let rate2 = r.pick(&[16_000u32, 44_100, 48_000]);
        if frames < 200 {
            continue;
        }
        let z = decode::decode(&p, rate2, ch).unwrap();
        let want = (frames as f64 * rate2 as f64 / rate as f64).round() as i64;
        assert!(z.len() % ch as usize == 0 && (z.len() as i64 / ch as i64 - want).abs() <= 3, "{ctx} 换到 {rate2} 后 {} 帧，应为 {want}", z.len() / ch as usize);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn beats_finds_fast_clean_drum_tempo() {
    for bpm in [158.0, 160.0, 165.0, 168.0, 175.0, 180.0, 190.0, 200.0] {
        let x = drums(&mut Rng::new(bpm as u64), bpm, 0.3, 24.0);
        let b = beats::find(&x, 0.0);
        assert!((b.bpm - bpm).abs() < 1.5, "真实 {bpm} bpm 估成 {}", b.bpm);
        check_drum_grid(&b, bpm, 0.3, 24.0);
    }
}

#[test]
fn beats_finds_slow_clean_drum_tempo() {
    for bpm in [60.0, 65.0, 70.0, 75.0, 80.0, 83.0] {
        let x = drums(&mut Rng::new(bpm as u64), bpm, 0.3, 24.0);
        let b = beats::find(&x, 0.0);
        assert!((b.bpm - bpm).abs() < 1.5, "真实 {bpm} bpm 估成 {}", b.bpm);
        check_drum_grid(&b, bpm, 0.3, 24.0);
    }
}

fn check_drum_grid(b: &beats::Beats, bpm: f64, off: f64, seconds: f64) {
    let p = 60.0 / bpm;
    assert!(b.stable && (b.bpm - bpm).abs() < 1.5, "{bpm} {b:?}");
    let expected = ((seconds - off) / p).ceil() as usize;
    assert!(b.beats.len().abs_diff(expected) <= 1, "{bpm} {b:?}");
    for (i, t) in b.beats.iter().enumerate() {
        assert!((*t as f64 / 1e6 - off - i as f64 * p).abs() < 0.04, "{bpm} {i} {t}");
    }
}

#[test]
fn beats_distinguishes_double_tempo_from_offbeats_and_respects_hints() {
    for bpm in [70.0, 84.0, 96.0] {
        for tempo in [bpm, bpm * 2.0] {
            let x = drums(&mut Rng::new(53), tempo, 0.17, 16.0);
            check_drum_grid(&beats::find(&x, 0.0), tempo, 0.17, 16.0);
            let hint = if tempo == bpm { 2.0 * bpm } else { bpm };
            let b = beats::find(&x, hint);
            assert!((b.bpm - hint).abs() < 1.5, "{tempo} {hint} {b:?}");
        }
    }
}

#[test]
fn beats_keeps_the_pulse_when_alternate_beats_are_accented() {
    let mut x = drums(&mut Rng::new(23), 120.0, 0.25, 16.0);
    for (i, v) in x.iter_mut().enumerate() {
        if ((i as f64 / BEAT_RATE as f64 - 0.25) / 0.5).floor() as i64 % 2 != 0 {
            *v *= 0.25;
        }
    }
    check_drum_grid(&beats::find(&x, 0.0), 120.0, 0.25, 16.0);
}
