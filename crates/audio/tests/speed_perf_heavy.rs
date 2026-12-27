
use std::path::Path;
use std::time::Instant;
use yunxin_audio::{decode, denoise, enhance, Reporter, RATE};

fn split(x: &[f32]) -> (Vec<f32>, Vec<f32>) {
    (x.iter().step_by(2).copied().collect(), x.iter().skip(1).step_by(2).copied().collect())
}

fn chunked(x: &[f32], block: usize, warm: usize, threads: usize) -> Vec<f32> {
    let starts: Vec<usize> = (0..x.len()).step_by(block).collect();
    let r = Reporter::silent();
    let parts: Vec<Vec<f32>> = std::thread::scope(|s| {
        let per = starts.len().div_ceil(threads.max(1));
        let hs: Vec<_> = starts
            .chunks(per.max(1))
            .map(|list| {
                let r = &r;
                s.spawn(move || {
                    list.iter()
                        .map(|&a| {
                            let from = a.saturating_sub(warm);
                            let to = (a + block).min(x.len());
                            let y = denoise::denoise(&x[from..to], 1, 1.0, r).unwrap();
                            y[a - from..].to_vec()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    parts.concat()
}

fn snr_db(want: &[f32], got: &[f32]) -> f64 {
    let (mut s, mut e) = (0f64, 0f64);
    for (a, b) in want.iter().zip(got) {
        s += (*a as f64).powi(2);
        e += (*a as f64 - *b as f64).powi(2);
    }
    10.0 * (s / e.max(1e-30)).log10()
}

#[test]
#[ignore]
fn denoise_enhance_times() {
    let Ok(list) = std::env::var("YX_BENCH_MEDIA") else { return eprintln!("没给 YX_BENCH_MEDIA，跳过") };
    let runs: usize = std::env::var("YX_BENCH_RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    let r = Reporter::silent();
    for file in list.split(',').filter(|s| !s.is_empty()) {
        let t = Instant::now();
        let x = decode::decode(Path::new(file), RATE, 2).unwrap();
        let dec = t.elapsed().as_secs_f64();
        let secs = x.len() as f64 / 2.0 / RATE as f64;
        let (l, rr) = split(&x);
        for run in 0..runs {
            let t = Instant::now();
            let stereo = denoise::denoise(&x, 2, 1.0, &r).unwrap();
            let dn_stereo = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let mono = denoise::denoise(&l, 1, 1.0, &r).unwrap();
            let dn_mono = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let (a, b) = std::thread::scope(|s| {
                let a = s.spawn(|| denoise::denoise(&l, 1, 1.0, &r).unwrap());
                let b = s.spawn(|| denoise::denoise(&rr, 1, 1.0, &r).unwrap());
                (a.join().unwrap(), b.join().unwrap())
            });
            let dn_two_threads = t.elapsed().as_secs_f64();
            let same = a.iter().zip(&b).flat_map(|(p, q)| [*p, *q]).eq(stereo.iter().copied());
            let t = Instant::now();
            let c = chunked(&l, RATE as usize * 10, RATE as usize, threads);
            let dn_chunked = t.elapsed().as_secs_f64();
            let t = Instant::now();
            let _ = enhance::enhance(&x, 2, RATE, 1.0, &r).unwrap();
            let en = t.elapsed().as_secs_f64();
            println!(
                "{}",
                serde_json::json!({ "file": file, "audio": secs, "run": run, "decode_48k_stereo": dec, "denoise_stereo": dn_stereo, "denoise_one_channel": dn_mono, "denoise_two_threads": dn_two_threads, "two_threads_identical": same, "denoise_chunked": dn_chunked, "chunked_threads": threads, "chunked_snr_db_vs_serial": snr_db(&mono, &c), "enhance_stereo": en })
            );
        }
    }
}
