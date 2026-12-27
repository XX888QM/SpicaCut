
use rustfft::{num_complex::Complex, FftPlanner};
use std::f64::consts::{FRAC_1_SQRT_2, PI};
use yunxin_audio::dsp::{gain_to_db, rms, Biquad};
use yunxin_audio::{loudness, voice, Reporter, RATE};

const SECS: usize = 8;

fn speech() -> Vec<f32> {
    let rate = RATE as f64;
    let n = SECS * RATE as usize;
    let res = |f: f64, c: f64, bw: f64| 1.0 / (1.0 + ((f - c) / bw).powi(2));
    let shape = |f: f64| (1.0 + 3.0 * res(f, 700.0, 150.0) + 2.0 * res(f, 1500.0, 200.0) + 1.5 * res(f, 2700.0, 300.0)) / (1.0 + (f / 400.0).powf(1.5));
    let mut seed: u32 = 5;
    let mut white = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f64 / u32::MAX as f64 * 2.0 - 1.0
    };
    let mut hiss: Vec<f32> = (0..n).map(|_| white() as f32).collect();
    for _ in 0..2 {
        Biquad::highpass(5000.0, FRAC_1_SQRT_2, RATE, 1).run(&mut hiss);
        Biquad::lowpass(9000.0, FRAC_1_SQRT_2, RATE, 1).run(&mut hiss);
    }
    let mut b = [0f64; 3];
    let (mut phi, mut out) = (0f64, Vec::with_capacity(n * 2));
    for (i, &h) in hiss.iter().enumerate() {
        let t = i as f64 / rate;
        let f0 = 150.0 + 30.0 * (2.0 * PI * 0.7 * t).sin();
        phi += 2.0 * PI * f0 / rate;
        let (k, u) = ((t / 0.25) as usize, (t % 0.25) / 0.18);
        let voiced = if u < 1.0 { 0.5 - 0.5 * (2.0 * PI * u).cos() } else { 0.0 };
        let mut v = 0.0;
        if voiced > 0.0 {
            for h in 1..=(7000.0 / f0) as usize {
                v += shape(h as f64 * f0) * (h as f64 * phi).sin();
            }
            v *= 0.12 * voiced;
        }
        let s = (t % 0.25 - 0.18) / 0.07;
        if k % 3 == 2 && (0.0..1.0).contains(&s) {
            v += 2.2 * (PI * s).sin() * h as f64;
        }
        let w = white();
        b[0] = 0.99765 * b[0] + w * 0.0990460;
        b[1] = 0.96300 * b[1] + w * 0.2965164;
        b[2] = 0.57000 * b[2] + w * 1.0526913;
        v += 0.004 * (b[0] + b[1] + b[2] + w * 0.1848) + 0.01 * (2.0 * PI * 50.0 * t).sin();
        out.extend([v as f32, (v * 0.97) as f32]);
    }
    out
}

fn band(x: &[f32], lo: f64, hi: f64) -> Vec<f32> {
    let mut y = x.to_vec();
    for _ in 0..2 {
        Biquad::highpass(lo, FRAC_1_SQRT_2, RATE, 2).run(&mut y);
        Biquad::lowpass(hi, FRAC_1_SQRT_2, RATE, 2).run(&mut y);
    }
    y
}

fn levels(x: &[f32]) -> Vec<f64> {
    x.chunks(RATE as usize / 100 * 2).map(|c| gain_to_db(rms(c))).collect()
}

fn clarity(x: &[f32]) -> f64 {
    let p = |lo, hi| rms(&band(x, lo, hi)).powi(2);
    10.0 * (p(1000.0, 4000.0) / (p(100.0, 1000.0) + p(4000.0, 12000.0))).log10()
}

fn sibilance_peak(x: &[f32]) -> f64 {
    levels(&band(x, 5000.0, 9000.0)).into_iter().fold(f64::MIN, f64::max)
}

#[test]
fn 人声增强_说话段提上来_齿音压下去_不破音_响度不变() {
    let x = speech();
    let r = Reporter::silent();
    let v = voice::Voice::from_id("enhance").unwrap();
    let t = std::time::Instant::now();
    let y = voice::apply(v, &x, 2, RATE, &r).unwrap();
    let ms = t.elapsed().as_millis();
    assert_eq!(y.len(), x.len());
    let (a, b) = (loudness::measure(&x, 2, RATE), loudness::measure(&y, 2, RATE));
    let (ca, cb) = (clarity(&x), clarity(&y));
    let (sa, sb) = (sibilance_peak(&x), sibilance_peak(&y));
    let peak = y.iter().fold(0f32, |m, v| m.max(v.abs()));
    println!("{SECS} 秒立体声 {ms} 毫秒；响度 {:.2} → {:.2} LUFS；说话段比别的段 {ca:.2} → {cb:.2} dB；齿音尖峰 {sa:.2} → {sb:.2} dB；峰值 {peak:.3}，真峰值 {:.2} dBTP", a.integrated, b.integrated, b.true_peak);
    assert!((b.integrated - a.integrated).abs() <= 1.0, "响度差了 {:.2} LU", b.integrated - a.integrated);
    assert!(cb - ca >= 1.5, "说话段没提上来：{ca:.2} → {cb:.2} dB");
    assert!(sb - sa <= -2.0, "齿音尖峰没压下去：{sa:.2} → {sb:.2} dB");
    assert!(peak <= 0.9 && b.true_peak <= -0.9, "破音了：峰值 {peak}，真峰值 {:.2}", b.true_peak);

    let half = voice::apply(voice::Voice::from_id("enhance:50").unwrap(), &x, 2, RATE, &r).unwrap();
    let ch = clarity(&half);
    assert!(ch > ca && ch < cb, "半力度 {ch:.2} 不在 {ca:.2} 和 {cb:.2} 中间");
    assert!((loudness::measure(&half, 2, RATE).integrated - a.integrated).abs() <= 1.0);

    if let Some(dir) = std::env::var_os("YUNXIN_SHOTS") {
        let file = std::path::Path::new(&dir).join("enhance-spectrum.svg");
        std::fs::write(&file, picture(&x, &y, (a.integrated, b.integrated), (ca, cb), (sa, sb))).unwrap();
        println!("频谱图：{}", file.display());
    }
}

fn spectrum(x: &[f32]) -> Vec<(f64, f64)> {
    const N: usize = 8192;
    let mono: Vec<f32> = x.chunks(2).map(|f| (f[0] + f[1]) / 2.0).collect();
    let fft = FftPlanner::<f32>::new().plan_fft_forward(N);
    let mut pow = vec![0f64; N / 2];
    let mut frames = 0;
    for start in (0..mono.len().saturating_sub(N)).step_by(N / 2) {
        let mut buf: Vec<Complex<f32>> = (0..N).map(|i| Complex::new(mono[start + i] * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()), 0.0)).collect();
        fft.process(&mut buf);
        for (p, c) in pow.iter_mut().zip(&buf) {
            *p += c.norm_sqr() as f64;
        }
        frames += 1;
    }
    let hz = RATE as f64 / N as f64;
    (0..160)
        .map(|k| {
            let f = 60.0 * (16000.0f64 / 60.0).powf(k as f64 / 159.0);
            let (lo, hi) = ((f * 2f64.powf(-1.0 / 12.0) / hz) as usize, ((f * 2f64.powf(1.0 / 12.0) / hz) as usize).max((f / hz) as usize + 1));
            let p = pow[lo..hi.min(N / 2)].iter().sum::<f64>() / (hi - lo).max(1) as f64 / frames.max(1) as f64;
            (f, 10.0 * (p / (N as f64).powi(2)).max(1e-14).log10())
        })
        .collect()
}

fn picture(x: &[f32], y: &[f32], lufs: (f64, f64), clar: (f64, f64), sib: (f64, f64)) -> String {
    let (sx, sy) = (spectrum(x), spectrum(y));
    let top = sx.iter().chain(&sy).map(|p| p.1).fold(f64::MIN, f64::max).ceil();
    let (lo_db, span) = (top - 70.0, 70.0);
    let px = |f: f64| 80.0 + (f / 60.0).ln() / (16000.0f64 / 60.0).ln() * 880.0;
    let py = |db: f64| 80.0 + (top - db).clamp(0.0, span) / span * 440.0;
    let line = |pts: &[(f64, f64)], color: &str| {
        let p: Vec<String> = pts.iter().map(|&(f, d)| format!("{:.1},{:.1}", px(f), py(d))).collect();
        format!(r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="2.5"/>"#, p.join(" "))
    };
    let mut s = String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="1000" viewBox="0 0 1000 1000" font-family="PingFang SC, Helvetica" font-size="18"><rect width="1000" height="1000" fill="#fff"/>"##);
    s += &format!(r##"<text x="80" y="40" font-size="24">人声增强前后（合成说话声）：灰 = 处理前，橙 = 处理后</text><text x="80" y="66" fill="#555">响度 {:.1} → {:.1} LUFS　说话段比别的段 {:+.1} → {:+.1} dB　齿音尖峰 {:.1} → {:.1} dB</text>"##, lufs.0, lufs.1, clar.0, clar.1, sib.0, sib.1);
    s += &format!(r##"<rect x="{:.1}" y="80" width="{:.1}" height="440" fill="#e8f6ec"/><rect x="{:.1}" y="80" width="{:.1}" height="440" fill="#fdecea"/>"##, px(1000.0), px(4000.0) - px(1000.0), px(5000.0), px(9000.0) - px(5000.0));
    s += &format!(r##"<text x="{:.1}" y="102" fill="#2e7d32">说话段 1–4 kHz</text><text x="{:.1}" y="102" fill="#c62828">齿音 5–9 kHz</text>"##, px(1000.0) + 6.0, px(5000.0) + 6.0);
    for f in [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0] {
        s += &format!(r##"<line x1="{0:.1}" y1="80" x2="{0:.1}" y2="520" stroke="#ccc"/><text x="{0:.1}" y="542" text-anchor="middle" fill="#555">{1}</text>"##, px(f), if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") });
    }
    for k in 0..=7 {
        let d = top - 10.0 * k as f64;
        s += &format!(r##"<line x1="80" y1="{0:.1}" x2="960" y2="{0:.1}" stroke="#eee"/><text x="72" y="{1:.1}" text-anchor="end" fill="#555">{2}</text>"##, py(d), py(d) + 6.0, d);
    }
    s += &format!(r##"<text x="520" y="566" text-anchor="middle" fill="#555">频率（Hz），纵轴 dB（{lo_db:.0}–{top:.0}）</text>"##);
    s += &line(&sx, "#9e9e9e");
    s += &line(&sy, "#ef6c00");
    let (lx, ly) = (levels(&band(x, 5000.0, 9000.0)), levels(&band(y, 5000.0, 9000.0)));
    let n = 400.min(lx.len());
    let hi = lx.iter().chain(&ly).take(n).cloned().fold(f64::MIN, f64::max).ceil();
    let tx = |i: usize| 80.0 + i as f64 / n as f64 * 880.0;
    let ty = |d: f64| 640.0 + (hi - d).clamp(0.0, 50.0) / 50.0 * 280.0;
    let trace = |v: &[f64], color: &str| {
        let p: Vec<String> = v.iter().take(n).enumerate().map(|(i, &d)| format!("{:.1},{:.1}", tx(i), ty(d))).collect();
        format!(r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="2"/>"#, p.join(" "))
    };
    s += r##"<text x="80" y="620" font-size="20">齿音段（5–9 kHz）每 10 毫秒的电平，前 4 秒：尖的是 s 声</text><rect x="80" y="640" width="880" height="280" fill="none" stroke="#ccc"/>"##;
    for k in 0..=5 {
        let d = hi - 10.0 * k as f64;
        s += &format!(r##"<text x="72" y="{:.1}" text-anchor="end" fill="#555">{d}</text>"##, ty(d) + 6.0);
    }
    s += &trace(&lx, "#9e9e9e");
    s += &trace(&ly, "#ef6c00");
    s += r##"<text x="520" y="950" text-anchor="middle" fill="#555">时间（秒）0 → 4</text></svg>"##;
    s
}
