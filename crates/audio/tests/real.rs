
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use yunxin_audio::{beats, decode, denoise, dsp, duck, loudness, mixer, stretch, talk, voice, Reporter, RATE};

fn quiet() -> Reporter {
    Reporter::silent()
}

fn music_dir() -> PathBuf {
    std::env::var_os("YX_E2E_MUSIC_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/library/music"))
}
fn talk_file() -> Option<PathBuf> {
    let p = std::env::var_os("YX_E2E_SAMPLE").or_else(|| std::env::var_os("YUNXIN_ASR_SAMPLE")).map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/验收口播.mp4"));
    if p.exists() {
        Some(p)
    } else {
        eprintln!("跳过：没有口播样片 {}", p.display());
        None
    }
}
fn fixture(name: &str) -> PathBuf {
    std::env::var_os("YX_E2E_AUDIO_REFERENCE").map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")).join(name)
}

fn ffmpeg_loudness(x: &[f32], channels: u16, rate: u32) -> (f64, f64) {
    let dir = std::env::temp_dir().join(format!("yx-a03-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let wav = dir.join(format!("{}.wav", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    decode::write_wav(&wav, x, channels, rate).unwrap();
    let out = Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-nostats", "-i"]).arg(&wav).args(["-af", "ebur128=peak=true", "-f", "null", "-"]).output().unwrap();
    std::fs::remove_file(&wav).ok();
    let log = String::from_utf8_lossy(&out.stderr);
    let sum = &log[log.rfind("Summary:").unwrap()..];
    let num = |key: &str| -> f64 { sum[sum.find(key).unwrap() + key.len()..].split_whitespace().next().unwrap().parse().unwrap() };
    (num("I:"), num("Peak:"))
}

#[test]
fn 踩点_自带配乐跟现版结果对得上() {
    let want: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(fixture("beats_js.json")).unwrap()).unwrap();
    let (mut total, mut matched) = (0usize, 0usize);
    let mut secs = 0.0;
    let t0 = Instant::now();
    for (name, js) in want.as_object().unwrap() {
        let file = music_dir().join(format!("{name}.m4a"));
        if !file.exists() {
            eprintln!("跳过：{}", file.display());
            continue;
        }
        let x = decode::decode(&file, beats::BEAT_RATE, 1).unwrap();
        secs += x.len() as f64 / beats::BEAT_RATE as f64;
        let r = beats::find(&x, 0.0);
        let js_beats: Vec<i64> = js["beats"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 1e6).round() as i64).collect();
        assert_eq!(r.stable, js["stable"].as_bool().unwrap(), "{name}");
        assert!((r.bpm - js["bpm"].as_f64().unwrap()).abs() <= 0.5, "{name}: {} vs {}", r.bpm, js["bpm"]);
        assert_eq!(r.strong as u64, js["strong"].as_u64().unwrap(), "{name}");
        let hit = js_beats.iter().filter(|t| r.beats.iter().any(|b| (b - *t).abs() < 30_000)).count();
        total += js_beats.len();
        matched += hit;
        let sparse = r.marks(beats::Density::Strong);
        assert!(sparse.iter().all(|t| r.beats.contains(t)) && sparse.len() * 4 >= r.beats.len().saturating_sub(3), "{name}");
    }
    if total > 0 {
        let rate = matched as f64 / total as f64;
        eprintln!("踩点：{matched}/{total} 个拍点跟现版差 30 毫秒以内（{:.1}%），{secs:.0} 秒音乐用了 {:?}", rate * 100.0, t0.elapsed());
        assert!(rate > 0.98, "{rate}");
    }
}

#[test]
fn 口播音量_跟现版levels_measure一模一样() {
    let Some(f) = talk_file() else { return };
    let mut x = decode::decode(&f, talk::TALK_RATE, 1).unwrap();
    x.truncate(60 * talk::TALK_RATE as usize);
    let js_l: Vec<i8> = std::fs::read(fixture("talk_levels_js.bin")).unwrap().into_iter().map(|b| b as i8).collect();
    let js_m: Vec<i8> = std::fs::read(fixture("talk_measure_js.bin")).unwrap().into_iter().map(|b| b as i8).collect();
    let (l, m) = (talk::levels(&x), talk::measure(&x));
    assert_eq!(l.len(), js_l.len());
    let off = |a: &[i8], b: &[i8]| a.iter().zip(b).filter(|(p, q)| (**p as i32 - **q as i32).abs() > 1).count();
    assert_eq!(off(&l, &js_l), 0);
    assert_eq!(off(&m, &js_m), 0);
    assert!(!talk::quiet(&m, 0, 40_000_000, 300_000).is_empty());
}

#[test]
fn 响度_ffmpeg复核_单声道不会响3分贝() {
    let Some(f) = talk_file() else { return };
    let voice_mono = decode::decode(&f, RATE, 1).unwrap();
    for target in [-14.0, -16.0] {
        let mut v = voice_mono.clone();
        let r = loudness::normalize(&mut v, 1, RATE, target, -1.0).unwrap();
        let mut m = mixer::Mixer::new();
        let n = v.len() as usize;
        m.clips.push(mixer::Clip::new(Box::new(mixer::Pcm { data: v.into(), channels: 1 }), 0, 0, n));
        let st = m.render_all(4096, &quiet()).unwrap();
        let (i, tp) = ffmpeg_loudness(&st, 2, RATE);
        eprintln!("单声道口播 → {target}：自己量 {:.2} LUFS / {:.2} dBTP，ffmpeg 量 {i} LUFS / {tp} dBTP，限幅 {:.1} dB", r.after.integrated, r.after.true_peak, r.limited_db);
        assert!((i - target).abs() <= 0.15, "ffmpeg 量出 {i}");
        assert!(tp <= -0.9, "真峰值 {tp}");
    }
}

#[test]
fn 响度_ffmpeg复核_立体声配乐_要限幅的也准() {
    let music = music_dir().join("community-music-action-strike.m4a");
    if !music.exists() {
        return;
    }
    let x = decode::decode(&music, RATE, 2).unwrap();
    let before = loudness::measure(&x, 2, RATE);
    let (fi, ftp) = ffmpeg_loudness(&x, 2, RATE);
    eprintln!("配乐原样：自己量 {:.2} LUFS / {:.2} dBTP，ffmpeg 量 {fi} / {ftp}", before.integrated, before.true_peak);
    assert!((before.integrated - fi).abs() <= 0.1 && (before.true_peak - ftp).abs() <= 0.3);
    for target in [-14.0, -16.0, -9.0] {
        let mut y = x.clone();
        let t0 = Instant::now();
        let r = loudness::normalize(&mut y, 2, RATE, target, -1.0).unwrap();
        let el = t0.elapsed().as_secs_f64();
        let (i, tp) = ffmpeg_loudness(&y, 2, RATE);
        eprintln!("配乐 → {target}：自己量 {:.2} / {:.2} dBTP，ffmpeg 量 {i} / {tp}，限幅 {:.1} dB，{:.0} 秒用了 {:.0} 毫秒", r.after.integrated, r.after.true_peak, r.limited_db, x.len() as f64 / 2.0 / RATE as f64, el * 1000.0);
        assert!((i - target).abs() <= 0.15, "ffmpeg 量出 {i}");
        assert!(tp <= -0.9, "真峰值 {tp}");
    }
}

#[test]
fn 混音_配乐自动变小_导出速度() {
    let Some(f) = talk_file() else { return };
    let music = music_dir().join("community-music-city-run.m4a");
    if !music.exists() {
        return;
    }
    let speech16 = decode::decode(&f, 16_000, 1).unwrap();
    let sp = duck::speech(&speech16, 16_000);
    let len = speech16.len() as f64 / 16_000.0;
    let talking: f64 = sp.runs.iter().map(|(a, b)| (b - a) as f64 / 1e6).sum();
    eprintln!("口播 {len:.1} 秒，找到 {} 段说话，共 {talking:.1} 秒", sp.runs.len());
    assert!(sp.runs.len() >= 5 && talking > len * 0.4 && talking < len * 0.98);

    let voice48 = decode::decode(&f, RATE, 1).unwrap();
    let voice_copy = voice48.clone();
    let bgm = decode::decode(&music, RATE, 2).unwrap();
    let frames = voice48.len();
    let keys = duck::Duck::default().keys(&sp.runs, 0, yunxin_audio::us_of(frames as i64, RATE));
    let mut m = mixer::Mixer::new();
    m.clips.push(mixer::Clip::new(Box::new(mixer::Pcm { data: voice48.into(), channels: 1 }), 0, 0, frames));
    let mut c = mixer::Clip::new(Box::new(mixer::Pcm { data: bgm.clone().into(), channels: 2 }), 0, 0, frames.min(bgm.len() / 2));
    c.keys = keys.clone();
    c.fade_in = 1_500_000;
    c.fade_out = 2_500_000;
    m.clips.push(c);
    let t0 = Instant::now();
    let out = m.render_all(1024, &quiet()).unwrap();
    let el = t0.elapsed().as_secs_f64();
    eprintln!("混音 2 轨 {len:.1} 秒（音量线 {} 个点、淡入淡出）：{:.1} 毫秒，{:.0} 倍实时", keys.len(), el * 1000.0, len / el);
    let (a, b) = sp.runs.iter().copied().find(|(a, b)| b - a > 1_000_000).unwrap();
    let mid = yunxin_audio::envelope::level_at(&keys, (a + b) / 2);
    assert!((dsp::gain_to_db(mid as f64) + 17.0).abs() < 0.01);
    let f = yunxin_audio::frames_of((a + b) / 2, RATE) as usize;
    let music_at = out[f * 2] - voice_copy[f];
    assert!((music_at - bgm[f * 2] * mid * yunxin_audio::envelope::fade_gain(((a + b) / 2) as f64, (frames as f64) / 0.048, 1_500_000, 2_500_000)).abs() < 1e-4);
    assert_eq!(out.len(), frames * 2);

    let ten_min = 10 * 60 * RATE as usize;
    let src: std::sync::Arc<[f32]> = (0..ten_min * 2).map(|i| ((i % 1000) as f32 / 1000.0 - 0.5) * 0.1).collect::<Vec<_>>().into();
    let mut big = mixer::Mixer::new();
    for k in 0..10 {
        let mut c = mixer::Clip::new(Box::new(mixer::Pcm { data: src.clone(), channels: 2 }), k * 1000, 0, ten_min - 20_000);
        c.keys = (0..200).map(|j| yunxin_audio::envelope::Key::new(j * 3_000_000, if j % 2 == 0 { 1.0 } else { 0.3 })).collect();
        c.fade_in = 1_000_000;
        c.fade_out = 1_000_000;
        c.pan = 0.2;
        big.clips.push(c);
    }
    let t0 = Instant::now();
    let all = big.render_all(4096, &quiet()).unwrap();
    let el = t0.elapsed().as_secs_f64();
    eprintln!("混音 10 轨 × 10 分钟：{:.2} 秒，{:.0} 倍实时", el, 600.0 / el);
    let t0 = Instant::now();
    let mut blk = vec![0f32; 1024];
    for k in 0..1000 {
        big.render(k * 9973, &mut blk);
    }
    eprintln!("预览一块 512 帧（10 轨）：平均 {:.1} 微秒", t0.elapsed().as_secs_f64() * 1e6 / 1000.0);
    assert_eq!(all.len(), big.end() as usize * 2);
}

#[test]
fn 降噪_真口播加噪声_压噪不吃字_不错位() {
    let Some(f) = talk_file() else { return };
    let clean = decode::decode(&f, RATE, 1).unwrap();
    let clean = &clean[..20 * RATE as usize];
    let noise = decode::filter(&vec![0.0; clean.len()], 1, RATE, &format!("anull[v];anoisesrc=c=pink:a=0.01:r={RATE}:seed=5[n];[v][n]amix=inputs=2:duration=first:normalize=0")).unwrap();
    let noisy: Vec<f32> = clean.iter().zip(&noise).map(|(a, b)| a + b).collect();
    let t0 = Instant::now();
    let out = denoise::denoise(&noisy, 1, 1.0, &quiet()).unwrap();
    let el = t0.elapsed().as_secs_f64();
    assert_eq!(out.len(), noisy.len());
    let corr = |l: i64| -> f64 { (1000..clean.len() - 1000).map(|i| clean[i] as f64 * out[(i as i64 + l) as usize] as f64).sum() };
    let best = (-240i64..=240).max_by(|a, b| corr(*a).total_cmp(&corr(*b))).unwrap();
    assert_eq!(best, 0, "降噪后错开了 {best} 个样本");
    let sp = duck::speech(&dsp::to_mono(clean, 1), RATE);
    let in_speech = |t: f64| sp.runs.iter().any(|&(a, b)| t >= a as f64 / 1e6 - 0.3 && t <= b as f64 / 1e6 + 0.3);
    let (mut gap_in, mut gap_out, mut sp_in, mut sp_out) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (k, (a, b)) in noisy.chunks(480).zip(out.chunks(480)).enumerate().skip(50) {
        if in_speech(k as f64 * 0.01) {
            sp_in.extend_from_slice(a);
            sp_out.extend_from_slice(b);
        } else {
            gap_in.extend_from_slice(a);
            gap_out.extend_from_slice(b);
        }
    }
    let gap_drop = dsp::gain_to_db(dsp::rms(&gap_in) / dsp::rms(&gap_out));
    let sp_drop = dsp::gain_to_db(dsp::rms(&sp_in) / dsp::rms(&sp_out));
    eprintln!("降噪：句间噪声压了 {gap_drop:.1} dB，说话处压了 {sp_drop:.1} dB，20 秒用了 {:.0} 毫秒（{:.0} 倍实时）", el * 1000.0, 20.0 / el);
    assert!(gap_drop > 10.0 && gap_drop <= 30.5, "{gap_drop}");
    assert!(sp_drop < 3.0, "{sp_drop}");
}

#[test]
fn 变速_真口播_长度精确_响度不变() {
    let Some(f) = talk_file() else { return };
    let x = decode::decode(&f, RATE, 2).unwrap();
    let frames = x.len() / 2;
    let (base, _) = ffmpeg_loudness(&x, 2, RATE);
    for speed in [0.5, 0.75, 1.5, 2.0] {
        let t0 = Instant::now();
        let y = stretch::stretch(&x, 2, RATE, speed, &quiet()).unwrap();
        let el = t0.elapsed().as_secs_f64();
        assert_eq!(y.len() / 2, stretch::out_len(frames, speed));
        let (i, _) = ffmpeg_loudness(&y, 2, RATE);
        eprintln!("变速 {speed}×：{:.1} 秒素材用了 {:.0} 毫秒（{:.0} 倍实时），响度 {i} vs 原来 {base}", frames as f64 / RATE as f64, el * 1000.0, frames as f64 / RATE as f64 / el);
        assert!((i - base).abs() < 1.0, "{speed}: {i} vs {base}");
    }
    let speed = yunxin_core::Speed::Curve(vec![[0.0, 0.5], [0.5, 3.0], [1.0, 1.0]]);
    let src_len = yunxin_audio::us_of(frames as i64, RATE);
    let len = yunxin_core::speed::local_of(&speed, src_len, src_len);
    let out = yunxin_audio::frames_of(len, RATE) as usize;
    let map = |o: f64| yunxin_core::speed::src_offset(&speed, src_len, (o / 0.048) as i64) as f64 * 0.048;
    let t0 = Instant::now();
    let y = stretch::stretch_map(&x, 2, RATE, out, map, &quiet()).unwrap();
    eprintln!("曲线变速：{:.1} 秒素材 → {:.1} 秒，用了 {:.0} 毫秒", frames as f64 / 48_000.0, out as f64 / 48_000.0, t0.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(y.len() / 2, out);
}

#[test]
fn 变声_20种都处理_长度不变_响度差不多() {
    let Some(f) = talk_file() else { return };
    let x = decode::decode(&f, RATE, 1).unwrap();
    let x = &x[2 * RATE as usize..8 * RATE as usize];
    let base = loudness::measure(x, 1, RATE).integrated;
    for v in voice::Voice::ALL {
        let t0 = Instant::now();
        let y = voice::apply(v, x, 1, RATE, &quiet()).unwrap();
        let el = t0.elapsed().as_secs_f64();
        assert_eq!(y.len(), x.len(), "{}", v.name());
        let l = loudness::measure(&y, 1, RATE);
        eprintln!("变声 {}（{:?}）：6 秒用了 {:.0} 毫秒，响度 {:.1}（原来 {base:.1}），真峰值 {:.1}", v.name(), v.engine(), el * 1000.0, l.integrated, l.true_peak);
        assert!((l.integrated - base).abs() < 6.0, "{} 响度 {}", v.name(), l.integrated);
        assert!(l.true_peak < 0.0, "{} 峰值 {}", v.name(), l.true_peak);
    }
}
