
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yunxin_preview::*;

const S: i64 = 1_000_000;
const CLIPS: i64 = 200;
const CLIP_LEN: i64 = 3 * S;

fn reps() -> usize {
    std::env::var("YX_BENCH_REPS").ok().and_then(|s| s.parse().ok()).unwrap_or(3)
}

fn bench_dir() -> PathBuf {
    let d = PathBuf::from(std::env::var("YX_BENCH_DIR").expect("要设 YX_BENCH_DIR（临时目录）"));
    std::fs::create_dir_all(d.join("draft")).unwrap();
    d
}

fn bench_src() -> PathBuf {
    let src = std::env::var_os("YX_BENCH_SRC").or_else(|| std::env::var_os("YX_E2E_SAMPLE"));
    std::fs::canonicalize(src.expect("请设置 YX_BENCH_SRC 或 YX_E2E_SAMPLE")).expect("找不到测速样片")
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() { f64::NAN } else { v[v.len() / 2] }
}

fn pct(v: &[f64], p: f64) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    if v.is_empty() { f64::NAN } else { v[((v.len() - 1) as f64 * p).round() as usize] }
}

fn report(name: &str, v: &[f64]) {
    eprintln!("BENCH {name}: median {:.1} ms  min {:.1}  p90 {:.1}  max {:.1}  n={}  all={:?}", median(v), pct(v, 0.0), pct(v, 0.9), pct(v, 1.0), v.len(), v.iter().map(|x| (x * 10.0).round() / 10.0).collect::<Vec<_>>());
}

fn tools() -> yunxin_media::Tools {
    let real = yunxin_media::Tools::locate(None).expect("要有 ffmpeg");
    if std::env::var("YX_COUNT").is_err() {
        return real;
    }
    let d = bench_dir().join("count");
    std::fs::create_dir_all(&d).unwrap();
    let log = d.join("calls.log");
    let wrap = |name: &str, to: &Path| {
        let p = d.join(name);
        std::fs::write(&p, format!("#!/bin/sh\necho {name} >> '{}'\nexec '{}' \"$@\"\n", log.display(), to.display())).unwrap();
        std::process::Command::new("chmod").arg("+x").arg(&p).status().unwrap();
        p
    };
    yunxin_media::Tools { ffmpeg: wrap("ffmpeg", &real.ffmpeg), ffprobe: wrap("ffprobe", &real.ffprobe) }
}

fn calls() -> (usize, usize) {
    let s = std::fs::read_to_string(bench_dir().join("count/calls.log")).unwrap_or_default();
    (s.lines().filter(|l| *l == "ffmpeg").count(), s.lines().filter(|l| *l == "ffprobe").count())
}

fn count_since(name: &str, before: (usize, usize)) {
    if std::env::var("YX_COUNT").is_ok() {
        let now = calls();
        eprintln!("COUNT {name}: ffmpeg {} 个, ffprobe {} 个", now.0 - before.0, now.1 - before.1);
    }
}

fn long_source(t: &yunxin_media::Tools) -> PathBuf {
    let dir = bench_dir().join("draft");
    let long = dir.join("long.mp4");
    if !long.exists() {
        let src = bench_src();
        let list = bench_dir().join("list.txt");
        std::fs::write(&list, (0..15).map(|_| format!("file '{}'\n", src.display())).collect::<String>()).unwrap();
        assert!(std::process::Command::new(&t.ffmpeg).args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"]).arg(&list).args(["-c", "copy"]).arg(&long).status().unwrap().success());
    }
    long
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

fn big_project(t: &yunxin_media::Tools, captions: bool) -> (yunxin_core::Project, PathBuf) {
    let long = long_source(t);
    let info = yunxin_media::probe(t, &long).unwrap();
    let total = (info.duration * 1e6) as i64;
    let mut r = Lcg(7);
    let video: Vec<_> = (0..CLIPS)
        .map(|i| {
            let src_in = if std::env::var("YX_TALK").is_ok() { i * (CLIP_LEN + 90_000) } else { (r.next() as i64 % ((total - CLIP_LEN - S) / S)) * S };
            serde_json::json!({ "id": format!("v{i}"), "start": i * CLIP_LEN, "src_in": src_in, "src_out": src_in + CLIP_LEN,
                "source": { "type": "video", "path": "long.mp4", "duration": total } })
        })
        .collect();
    let cues: Vec<_> = (0..CLIPS)
        .map(|i| serde_json::json!({ "id": format!("q{i}"), "start": i * CLIP_LEN, "src_in": 0, "src_out": CLIP_LEN,
            "source": { "type": "cue", "text": format!("第{i}句 星河租车欢迎您来西安自驾游") } }))
        .collect();
    let mut tracks = vec![serde_json::json!({ "id": "main", "kind": "video", "main": true, "clips": video })];
    if captions {
        tracks.push(serde_json::json!({ "id": "cap", "kind": "caption", "clips": cues }));
    }
    let p = yunxin_core::Project::from_json(&serde_json::json!({ "version": 1, "stage": { "width": 1080, "height": 1920, "fps": { "num": 30, "den": 1 } }, "tracks": tracks }).to_string())
        .unwrap_or_else(|e| panic!("{}", e.message));
    let dir = bench_dir().join("draft");
    p.save(dir.join("project.json")).unwrap();
    (p, dir)
}

fn fonts() -> yunxin_render_text::FontLib {
    let mut f = yunxin_render_text::FontLib::new();
    f.load_system();
    f
}

fn grab(ctx: &GpuContext, ps: &ProjectSource, t: i64, want: Want, w: u32, h: u32) -> f64 {
    let t0 = Instant::now();
    let f = ps.frame_at(t, want, w, h).unwrap_or_else(|e| panic!("{t}: {e}"));
    ctx.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    drop(f);
    assert!(ps.last_error().is_none(), "{t}: {:?}", ps.last_error());
    ms(t0.elapsed())
}

#[test]
#[ignore]
fn cold_start() {
    let t0 = Instant::now();
    let tools = yunxin_media::Tools::locate(None).unwrap();
    let a = t0.elapsed();
    let ctx = GpuContext::new().unwrap();
    let b = t0.elapsed();
    let f = fonts();
    let c = t0.elapsed();
    drop(f);
    let ps = ProjectSource::new(&ctx, tools, fonts);
    let d = t0.elapsed();
    let p = yunxin_core::Project::from_json(r##"{"version":1,"stage":{"width":1080,"height":1920,"fps":{"num":30,"den":1}},"tracks":[{"id":"t1","kind":"video","main":true,"clips":[{"id":"c1","start":0,"src_in":0,"src_out":1000000,"source":{"type":"solid","color":"#C04020"}}]},{"id":"cap","kind":"caption","clips":[{"id":"q","start":0,"src_in":0,"src_out":1000000,"source":{"type":"cue","text":"星河租车欢迎您"}}]}]}"##).unwrap();
    ps.set_project(p, Some(&std::env::temp_dir()));
    let first = grab(&ctx, &ps, 0, Want::Still, 1080, 1920);
    let e = t0.elapsed();
    let second = grab(&ctx, &ps, 500_000, Want::Still, 1080, 1920);
    eprintln!(
        "BENCH cold_start: tools {:.1} ms, gpu {:.1}, fonts {:.1}, project_source(renderer+fonts) {:.1}, first_frame {:.1}, total_to_first_frame {:.1}, second_frame {:.1}",
        ms(a),
        ms(b - a),
        ms(c - b),
        ms(d - c),
        first,
        ms(e),
        second
    );
}

#[test]
#[ignore]
fn open_big_project() {
    let tools = tools();
    let ctx = GpuContext::new().unwrap();
    let (p, dir) = big_project(&tools, true);
    let file = dir.join("project.json");
    eprintln!("草稿文件 {} KB，{} 段视频 + {} 条字幕，{:.0} 秒", std::fs::metadata(&file).unwrap().len() / 1024, CLIPS, CLIPS, yunxin_core::duration(&p) as f64 / 1e6);
    let n = reps();
    report("open.load_json", &(0..n.max(5)).map(|_| { let t0 = Instant::now(); yunxin_core::Project::load(&file).unwrap(); ms(t0.elapsed()) }).collect::<Vec<_>>());
    let long = dir.join("long.mp4");
    report("open.probe_long", &(0..n.max(5)).map(|_| { let t0 = Instant::now(); yunxin_media::probe(&tools, &long).unwrap(); ms(t0.elapsed()) }).collect::<Vec<_>>());

    let (mut still, mut play, mut set) = (vec![], vec![], vec![]);
    for _ in 0..n {
        let ps = ProjectSource::new(&ctx, tools.clone(), fonts);
        grab(&ctx, &ps, 0, Want::Still, 64, 64);
        let t0 = Instant::now();
        ps.set_project(p.clone(), Some(&dir));
        set.push(ms(t0.elapsed()));
        let before = calls();
        still.push(grab(&ctx, &ps, 0, Want::Still, 1080, 1920));
        count_since("open.first_still_frame", before);
        play.push(grab(&ctx, &ps, 0, Want::Play, 540, 960));
    }
    report("open.set_project", &set);
    report("open.first_still_frame_1080x1920", &still);
    report("open.first_play_frame_540x960", &play);

    let mut mix = vec![];
    for _ in 0..n {
        let before = calls();
        let t0 = Instant::now();
        let mut cache = yunxin_export::AudioCache::default();
        yunxin_export::build_mixer_cached(&tools, &p, &dir, &mut cache).unwrap();
        mix.push(ms(t0.elapsed()));
        count_since("open.build_mixer", before);
        if mix.len() == 1 {
            let t1 = Instant::now();
            yunxin_export::build_mixer_cached(&tools, &p, &dir, &mut cache).unwrap();
            eprintln!("BENCH open.build_mixer_cached_hit: {:.1} ms", ms(t1.elapsed()));
        }
    }
    report("open.build_mixer_cold", &mix);
    let mut ranges: Vec<(i64, i64)> = p.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out)).collect();
    ranges.sort();
    ranges.dedup();
    let par: Vec<f64> = (0..n)
        .map(|_| {
            let t0 = Instant::now();
            std::thread::scope(|s| {
                for k in 0..8 {
                    let (tools, long, ranges) = (&tools, &long, &ranges);
                    s.spawn(move || {
                        for &(a, b) in ranges.iter().skip(k).step_by(8) {
                            let mut o = yunxin_media::AudioOpts::new(48_000, 2);
                            (o.from, o.to) = (a as f64 / 1e6, Some(b as f64 / 1e6));
                            yunxin_media::decode_audio(tools, long, &o).unwrap();
                        }
                    });
                }
            });
            ms(t0.elapsed())
        })
        .collect();
    report(&format!("open.audio_decode_{}_ranges_8_threads (方案估算)", ranges.len()), &par);

    let cache_dir = bench_dir().join("cache");
    let (mut cold, mut warm) = (vec![], vec![]);
    for _ in 0..n {
        let _ = std::fs::remove_dir_all(cache_dir.join("wave"));
        let before = calls();
        let t0 = Instant::now();
        yunxin_media::waveform(&tools, &long, &cache_dir).unwrap();
        cold.push(ms(t0.elapsed()));
        count_since("open.waveform_cold", before);
        let t0 = Instant::now();
        yunxin_media::waveform(&tools, &long, &cache_dir).unwrap();
        warm.push(ms(t0.elapsed()));
    }
    report("open.waveform_cold_long", &cold);
    report("open.waveform_warm_long", &warm);

    for count in [4u32, 64, 512] {
        let (mut cold, mut warm) = (vec![], vec![]);
        for _ in 0..(if count == 512 { 1 } else { n }) {
            let _ = std::fs::remove_dir_all(cache_dir.join("thumbs"));
            let before = calls();
            let t0 = Instant::now();
            yunxin_media::filmstrip(&tools, &long, count, 320, 180, &cache_dir).unwrap();
            cold.push(ms(t0.elapsed()));
            count_since(&format!("open.filmstrip_{count}_cold"), before);
            let t0 = Instant::now();
            yunxin_media::filmstrip(&tools, &long, count, 320, 180, &cache_dir).unwrap();
            warm.push(ms(t0.elapsed()));
        }
        report(&format!("open.filmstrip_{count}_cold"), &cold);
        report(&format!("open.filmstrip_{count}_warm"), &warm);
    }
}

#[test]
#[ignore]
fn scrub_cold_and_warm() {
    let tools = tools();
    let ctx = GpuContext::new().unwrap();
    let (p, dir) = big_project(&tools, true);
    let ps = ProjectSource::new(&ctx, tools.clone(), fonts);
    ps.set_project(p.clone(), Some(&dir));
    grab(&ctx, &ps, 0, Want::Scrub, 540, 960);
    let total = yunxin_core::duration(&p);
    let mut r = Lcg(42);
    let spots: Vec<i64> = (0..(10 * reps()).max(30)).map(|_| (r.next() as i64 % (total / 33_333 - 40)) * 33_333 + 20 * 33_333).collect();
    let (mut cold, mut next, mut fwd, mut back, mut still) = (vec![], vec![], vec![], vec![], vec![]);
    let before = calls();
    for (k, &t) in spots.iter().enumerate() {
        cold.push(grab(&ctx, &ps, t, Want::Scrub, 540, 960));
        next.push(grab(&ctx, &ps, t + 33_333, Want::Scrub, 540, 960));
        fwd.push(grab(&ctx, &ps, t + 500_000, Want::Scrub, 540, 960));
        back.push(grab(&ctx, &ps, t + 300_000, Want::Scrub, 540, 960));
        if k % 3 == 0 {
            still.push(grab(&ctx, &ps, t + 300_000, Want::Still, 1080, 1920));
        }
    }
    count_since(&format!("scrub.{} 个冷位置（每个位置冷+热 4 帧，每 3 个加一张全分辨率）", spots.len()), before);
    report("scrub.cold_far_jump_540x960", &cold);
    report("scrub.warm_next_frame", &next);
    report("scrub.warm_forward_0.5s", &fwd);
    report("scrub.warm_back_0.2s", &back);
    report("scrub.settle_still_1080x1920", &still);

    let long = dir.join("long.mp4");
    let src = yunxin_media::Source::open(&tools, &long).unwrap();
    let opts = |w, h, hw| yunxin_media::FrameOpts { width: w, height: h, fps: None, format: yunxin_media::PixFmt::Nv12, hw };
    let part = |name: &str, f: &mut dyn FnMut(f64)| {
        let mut r = Lcg(9);
        let v: Vec<f64> = (0..(5 * reps()).max(15))
            .map(|_| {
                let m = (r.next() % 600) as f64 + 0.37;
                let t0 = Instant::now();
                f(m);
                ms(t0.elapsed())
            })
            .collect();
        report(name, &v);
    };
    part("scrub.part.ffprobe_open", &mut |_| drop(yunxin_media::Source::open(&tools, &long).unwrap()));
    for (w, h) in [(540u32, 960u32), (1080, 1920)] {
        for hw in [true, false] {
            part(&format!("scrub.part.ffmpeg_first_frame_{w}x{h}_{}", if hw { "hw" } else { "sw" }), &mut |m| {
                let mut it = src.frames(m, m + 2.0, &opts(w, h, hw)).unwrap();
                assert!(it.next().unwrap().is_ok());
            });
        }
    }
    for hw in [true, false] {
        let mut it = src.frames(100.0, 120.0, &opts(540, 960, hw)).unwrap();
        it.next().unwrap().unwrap();
        let v: Vec<f64> = (0..60).map(|_| { let t0 = Instant::now(); it.next().unwrap().unwrap(); ms(t0.elapsed()) }).collect();
        report(&format!("scrub.part.sequential_frame_540x960_{}", if hw { "hw" } else { "sw" }), &v);
    }
    let (pc, _) = big_project(&tools, true);
    let mut only_text = pc.clone();
    only_text.tracks.retain(|t| t.kind != yunxin_core::TrackKind::Video);
    only_text.tracks.insert(0, serde_json::from_value(serde_json::json!({ "id": "main", "kind": "video", "main": true, "clips": [{ "id": "s", "start": 0, "src_in": 0, "src_out": total, "source": { "type": "solid", "color": "#304050" } }] })).unwrap());
    let pt = ProjectSource::new(&ctx, tools.clone(), fonts);
    pt.set_project(only_text, Some(&dir));
    let v: Vec<f64> = spots.iter().take(30).map(|&t| grab(&ctx, &pt, t, Want::Scrub, 540, 960)).collect();
    report("scrub.part.render_captions_no_video_540x960", &v);
    let v: Vec<f64> = spots.iter().take(15).map(|&t| grab(&ctx, &pt, t, Want::Still, 1080, 1920)).collect();
    report("scrub.part.render_captions_no_video_1080x1920", &v);

    drop(ps);
    let ps = Arc::new(ProjectSource::new(&ctx, tools.clone(), fonts));
    ps.set_project(p.clone(), Some(&dir));
    let sink = Arc::new(Last::default());
    let cfg = PlayerConfig { fps: Fps::new(30, 1), full_size: (1080, 1920), preview_size: (540, 960), duration: total, workers: 1, audio_device: false, ..Default::default() };
    let player = Player::new(cfg, ps.clone(), silence(), sink.clone());
    let (mut c, mut h) = (vec![], vec![]);
    let fps = Fps::new(30, 1);
    for &t in spots.iter().take(20) {
        let (n, t) = (fps.frame_of(t), fps.time_of(fps.frame_of(t)));
        c.push(sink.wait_for(|| player.scrub(t), t, false));
        let t1 = fps.time_of(n + 1);
        sink.wait_for(|| player.scrub(t1), t1, false);
        h.push(sink.wait_for(|| player.scrub(t), t, false));
    }
    report("scrub.player_cold_scrub_to_present", &c);
    report("scrub.player_hot_scrub_back_to_cached", &h);
    drop(player);
}

#[derive(Default)]
struct Last(Mutex<Vec<(i64, bool, Instant)>>);
impl FrameSink for Last {
    fn present(&self, _: &Arc<Frame>, t: i64, full: bool) -> bool {
        self.0.lock().unwrap().push((t, full, Instant::now()));
        true
    }
}
impl Last {
    fn wait_for(&self, act: impl FnOnce(), t: i64, full: bool) -> f64 {
        self.0.lock().unwrap().clear();
        let t0 = Instant::now();
        act();
        loop {
            if let Some(x) = self.0.lock().unwrap().iter().find(|x| x.0 == t && (x.1 || !full)) {
                return ms(x.2 - t0);
            }
            assert!(t0.elapsed() < Duration::from_secs(20), "等不到 {t} 上屏");
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

#[test]
#[ignore]
fn playback_fps() {
    let tools = tools();
    let ctx = GpuContext::new().unwrap();
    let (p, dir) = big_project(&tools, true);
    let fps = Fps::new(30, 1);
    for (w, h, frames) in [(540u32, 960u32, 900i64), (1080, 1920, 450)] {
        for rep in 0..reps() {
            let ps = ProjectSource::new(&ctx, tools.clone(), fonts);
            ps.set_project(p.clone(), Some(&dir));
            let start = (rep as i64 * 37 + 5) * 90;
            grab(&ctx, &ps, fps.time_of(start), Want::Play, w, h);
            let before = calls();
            let t0 = Instant::now();
            let per: Vec<f64> = (1..frames).map(|k| grab(&ctx, &ps, fps.time_of(start + k), Want::Play, w, h)).collect();
            let all = t0.elapsed().as_secs_f64();
            count_since(&format!("play.throughput_{w}x{h} {frames} 帧"), before);
            let seam: Vec<f64> = per.iter().enumerate().filter(|(k, _)| (start + *k as i64 + 1) % 90 == 0).map(|(_, x)| *x).collect();
            let inside: Vec<f64> = per.iter().enumerate().filter(|(k, _)| (start + *k as i64 + 1) % 90 != 0).map(|(_, x)| *x).collect();
            eprintln!("BENCH play.throughput_{w}x{h} rep{rep}: {:.1} fps（{} 帧 {:.2} 秒）", per.len() as f64 / all, per.len(), all);
            report(&format!("play.frame_inside_clip_{w}x{h}_rep{rep}"), &inside);
            report(&format!("play.frame_at_clip_seam_{w}x{h}_rep{rep}"), &seam);
        }
    }
    let secs: u64 = std::env::var("YX_PLAY_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    for rep in 0..reps() {
        let ps = Arc::new(ProjectSource::new(&ctx, tools.clone(), fonts));
        ps.set_project(p.clone(), Some(&dir));
        let sink = Arc::new(Last::default());
        let cfg = PlayerConfig { fps, full_size: (1080, 1920), preview_size: (540, 960), duration: yunxin_core::duration(&p), workers: 1, audio_device: false, ..Default::default() };
        let player = Player::new(cfg, ps.clone(), silence(), sink.clone());
        let at = fps.time_of((rep as i64 * 41 + 3) * 90);
        sink.wait_for(|| player.seek(at), at, true);
        let s0 = player.status();
        player.play();
        std::thread::sleep(Duration::from_secs(secs));
        player.pause();
        let s1 = player.status();
        let shown = s1.presented - s0.presented;
        eprintln!(
            "BENCH play.realtime_540x960 rep{rep}: 上屏 {:.1} 帧/秒，丢 {} 帧（{} 秒，播放头走了 {:.2} 秒）",
            shown as f64 / secs as f64,
            s1.dropped - s0.dropped,
            secs,
            (s1.pos - at) as f64 / 1e6
        );
        drop(player);
    }
}

#[test]
#[ignore]
fn proxy_make_and_scrub() {
    let tools = tools();
    let ctx = GpuContext::new().unwrap();
    let (p, dir) = big_project(&tools, true);
    let out = bench_dir().join("proxy");
    std::fs::create_dir_all(&out).unwrap();
    let src = bench_src();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let o = yunxin_media::ProxyOpts::default();
    let v: Vec<f64> = (0..reps())
        .map(|i| {
            let t0 = Instant::now();
            yunxin_media::make_proxy(&tools, &src, &out.join(format!("short{i}.mp4")), &o, &stop, |_| {}).unwrap();
            ms(t0.elapsed())
        })
        .collect();
    report("proxy.make_41s_540p", &v);
    let long_proxy = out.join("long.proxy.mp4");
    let v: Vec<f64> = (0..std::env::var("YX_LONG_PROXY_REPS").ok().and_then(|s| s.parse().ok()).unwrap_or(1))
        .map(|_| {
            let _ = std::fs::remove_file(&long_proxy);
            let t0 = Instant::now();
            yunxin_media::make_proxy(&tools, &dir.join("long.mp4"), &long_proxy, &o, &stop, |_| {}).unwrap();
            ms(t0.elapsed())
        })
        .collect();
    report("proxy.make_619s_540p", &v);

    let total = yunxin_core::duration(&p);
    for with_proxy in [false, true] {
        let ps = ProjectSource::new(&ctx, tools.clone(), fonts);
        ps.set_project(p.clone(), Some(&dir));
        if with_proxy {
            let lp = long_proxy.clone();
            ps.set_proxies(move |_| Some(lp.clone()));
        }
        grab(&ctx, &ps, 0, Want::Scrub, 540, 960);
        let mut r = Lcg(42);
        let v: Vec<f64> = (0..(10 * reps()).max(30)).map(|_| grab(&ctx, &ps, (r.next() as i64 % (total / 33_333 - 40)) * 33_333 + 20 * 33_333, Want::Scrub, 540, 960)).collect();
        report(&format!("proxy.scrub_cold_540x960_{}", if with_proxy { "proxy" } else { "original" }), &v);
    }
}

#[test]
#[ignore]
fn loop_scrub() {
    let tools = tools();
    let ctx = GpuContext::new().unwrap();
    let (p, dir) = big_project(&tools, true);
    let ps = ProjectSource::new(&ctx, tools, fonts);
    ps.set_project(p.clone(), Some(&dir));
    let total = yunxin_core::duration(&p);
    let secs: u64 = std::env::var("YX_LOOP_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let (mut r, t0, mut n) = (Lcg(3), Instant::now(), 0);
    eprintln!("LOOP start pid {}", std::process::id());
    while t0.elapsed().as_secs() < secs {
        grab(&ctx, &ps, (r.next() as i64 % (total / 33_333 - 40)) * 33_333, Want::Scrub, 540, 960);
        n += 1;
    }
    eprintln!("BENCH loop_scrub: {n} 次，平均 {:.1} ms", ms(t0.elapsed()) / n as f64);
}

#[test]
#[ignore]
fn loop_play() {
    let tools = tools();
    let ctx = GpuContext::new().unwrap();
    let (p, dir) = big_project(&tools, true);
    let ps = ProjectSource::new(&ctx, tools, fonts);
    ps.set_project(p.clone(), Some(&dir));
    let secs: u64 = std::env::var("YX_LOOP_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let (fps, t0, mut k) = (Fps::new(30, 1), Instant::now(), 0i64);
    eprintln!("LOOP start pid {}", std::process::id());
    while t0.elapsed().as_secs() < secs {
        grab(&ctx, &ps, fps.time_of(k), Want::Play, 540, 960);
        k += 1;
    }
    eprintln!("BENCH loop_play: {k} 帧，{:.1} fps", k as f64 / t0.elapsed().as_secs_f64());
}
