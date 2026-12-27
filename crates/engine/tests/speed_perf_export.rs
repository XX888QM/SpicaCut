
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yunxin_core::{Layer, Project, Reporter, Us};
use yunxin_engine::out::{export_project_checked, FaceCheck};
use yunxin_engine::Config;
use yunxin_export as ex;
use yunxin_render as gfx;

const SECS: i64 = 60;
const FPS: u32 = 30;

fn work() -> PathBuf {
    let d = std::env::var_os("PERF_EXPORT_DIR").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("yx-perf-export"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn runs() -> usize {
    let n = std::env::var("PERF_EXPORT_RUNS").map_or(3, |v| v.parse().expect("PERF_EXPORT_RUNS 必须是正整数"));
    assert!(n > 0, "PERF_EXPORT_RUNS 必须是正整数");
    n
}

fn load() -> String {
    let o = std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    o.trim_matches(|c| c == '{' || c == '}' || c == ' ').to_string()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn cfg() -> Config {
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/slow-models/packs/face-yunet/2023mar/face_detection_yunet_2023mar.onnx");
    let model = std::env::var_os("YUNXIN_FACE_MODEL").map(PathBuf::from).unwrap_or(dev);
    Config { face_model: Some(model).filter(|p| p.is_file()), ..Config::from_env() }
}

fn us(s: f64) -> Us {
    (s * 1e6).round() as Us
}

fn base() -> serde_json::Value {
    let look = serde_json::json!({ "adjust": { "contrast": 0.15, "saturation": 0.2, "temperature": 0.1, "vibrance": 0.1 }, "filter": { "name": "cream", "intensity": 0.8 } });
    let clip = |id: &str, a: f64, b: f64| serde_json::json!({ "id": id, "start": us(a), "src_in": us(a), "src_out": us(b), "source": { "type": "video", "path": "src60.mp4", "duration": us(60.0) }, "visual": look });
    let mut c2 = clip("v2", 30.0, 60.0);
    c2["transition"] = serde_json::json!({ "kind": "dissolve", "duration": 800000 });
    let cues: Vec<serde_json::Value> = (0..SECS / 2)
        .map(|k| {
            let words: Vec<serde_json::Value> = ["这是", "第几句", "口播字幕"].iter().enumerate().map(|(i, w)| serde_json::json!({ "text": w, "start": i as i64 * 600_000, "end": (i as i64 + 1) * 600_000 })).collect();
            serde_json::json!({ "id": format!("q{k}"), "start": k * 2_000_000, "src_in": 0, "src_out": 2_000_000, "source": { "type": "cue", "text": "这是第几句口播字幕", "words": words } })
        })
        .collect();
    serde_json::json!({ "version": 1, "stage": { "width": 1080, "height": 1920, "fps": { "num": FPS, "den": 1 } }, "tracks": [
        { "id": "t1", "kind": "video", "main": true, "clips": [clip("v1", 0.0, 30.0), c2] },
        { "id": "cap", "kind": "caption", "clips": cues, "caption_style": { "highlight": "#ffd400" } }] })
}

fn with_template(dir: &Path) -> Option<serde_json::Value> {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/ui/src/api/mock-media");
    if !samples.is_dir() {
        return None;
    }
    let road = yunxin_templates::templates().into_iter().find(|x| x.id == "road")?;
    let secs = (road.beats * road.music.beat).min(SECS as f64);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let mut media = Vec::new();
    for (i, p) in road.samples.iter().enumerate() {
        let name = format!("assets/{i}-{p}.jpg");
        if !dir.join(&name).is_file() {
            std::fs::copy(samples.join(format!("t{}.jpg", 5 + i % 4)), dir.join(&name)).ok()?;
        }
        media.push(serde_json::json!({ "path": name }));
    }
    eprintln!("模板 road：{secs:.1} 秒，{} 张图", media.len());
    let mut p = base();
    p["tracks"].as_array_mut().unwrap().insert(1, serde_json::json!({ "id": "tp", "kind": "video", "clips": [
        { "id": "tpl", "start": 0, "src_in": 0, "src_out": us(secs), "source": { "type": "template", "template": "road", "params": { "fill": { "media": media } }, "duration": us(secs) } }] }));
    Some(p)
}

fn project(v: &serde_json::Value) -> Project {
    Project::from_json(&v.to_string()).unwrap_or_else(|e| panic!("{}", e.message))
}

fn masked(dir: &Path, cfg: &Config) -> Project {
    let cache = dir.join("masked.json");
    if let Ok(s) = std::fs::read_to_string(&cache) {
        return Project::from_json(&s).unwrap();
    }
    cfg.yunet().expect("初始化人脸检测失败");
    let pdir = dir.join("mask-draft");
    let _ = std::fs::remove_dir_all(&pdir);
    std::fs::create_dir_all(&pdir).unwrap();
    std::fs::hard_link(dir.join("src60.mp4"), pdir.join("src60.mp4")).or_else(|_| std::fs::copy(dir.join("src60.mp4"), pdir.join("src60.mp4")).map(|_| ())).unwrap();
    project(&base()).save(pdir.join(yunxin_engine::session::FILE)).unwrap();
    let mut s = yunxin_engine::Session::open(&pdir, cfg.clone()).unwrap();
    let at = Instant::now();
    let got = s.run("yunxin.pic-mask", &serde_json::json!({ "kind": "faces" }), &Reporter::silent()).unwrap();
    eprintln!("打码（不算导出）：{:.1?}，{}", at.elapsed(), got.lines.join(" / "));
    let p = s.project().clone();
    std::fs::write(&cache, p.to_json()).unwrap();
    drop(s);
    let _ = std::fs::remove_dir_all(&pdir);
    p
}

type Marks = Arc<Mutex<Vec<(String, f64, f64, u64, u64)>>>;

fn marking(t0: Instant) -> (Reporter, Marks) {
    let marks: Marks = Arc::default();
    let m = marks.clone();
    let r = Reporter::new(move |p| {
        let s = t0.elapsed().as_secs_f64();
        let mut m = m.lock().unwrap();
        match m.iter_mut().find(|x| x.0 == p.task) {
            Some(x) => (x.2, x.3, x.4) = (s, p.done, p.total),
            None => m.push((p.task.clone(), s, s, p.done, p.total)),
        }
    });
    (r, marks)
}

fn e2e(name: &str, p: &Project, dir: &Path, uhd: bool, cfg: &Config) {
    let mut times = Vec::new();
    for k in 0..runs() {
        let out = dir.join(format!("out-{name}-{k}.mp4"));
        let _ = std::fs::remove_file(&out);
        let mut o = ex::ExportOptions::new(&out);
        o.font_dirs = cfg.font_dirs.clone();
        if uhd {
            o.resolution = Some(ex::Resolution::K4);
        }
        let before = load();
        let t0 = Instant::now();
        let (r, marks) = marking(t0);
        let got = export_project_checked(p, dir, &o, FaceCheck::Auto(cfg), &r);
        let took = t0.elapsed().as_secs_f64();
        let m: Vec<String> = marks.lock().unwrap().iter().map(|(t, a, b, d, n)| format!("{t} {a:.2}–{b:.2}s({d}/{n})")).collect();
        let got = match got {
            Ok(g) => g,
            Err(e) => {
                let msg: String = e.message.chars().take(120).collect();
                eprintln!("[e2e] {name} 第{k}次：{took:.2} 秒，没过：{msg}…；负载 {before}；进度：{}", m.join("，"));
                continue;
            }
        };
        eprintln!("[e2e] {name} 第{k}次：{took:.2} 秒，{} 帧 {}×{}，打码 {} 段，负载 {before}；进度：{}", got.frames, got.video.width, got.video.height, got.masked_count, m.join("，"));
        if !got.problems.is_empty() {
            eprintln!("    校验提示：{:?}", got.problems);
        }
        times.push(took);
        if k + 1 < runs() {
            let _ = std::fs::remove_file(&out);
        }
    }
    assert_eq!(times.len(), runs(), "{name} 导出未全部成功，不统计中位数");
    let med = median(times.clone());
    eprintln!("[e2e] {name} 中位数 {med:.2} 秒（实时的 {:.1} 倍），各次 {times:.2?}", SECS as f64 / med);
}

#[test]
#[ignore]
fn e2e_a_1080() {
    let dir = work();
    e2e("A-1080", &project(&base()), &dir, false, &cfg());
}

#[test]
#[ignore]
fn e2e_b_4k() {
    let dir = work();
    e2e("B-4K", &project(&base()), &dir, true, &cfg());
}

#[test]
#[ignore]
fn e2e_c_mask() {
    let dir = work();
    let cfg = cfg();
    let p = masked(&dir, &cfg);
    e2e("C-打码", &p, &dir, false, &cfg);
    let mut plain = p.clone();
    for c in plain.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
        (c.visual.adjust, c.visual.filter) = (Default::default(), None);
    }
    e2e("C2-打码不调色", &plain, &dir, false, &cfg);
}

#[test]
#[ignore]
fn e2e_d_template() {
    let dir = work();
    let v = with_template(&dir).expect("缺少模板或现版样片");
    e2e("D-模板", &project(&v), &dir, false, &cfg());
}

fn produce(p: &Project, dir: &Path, w: u32, h: u32, workers: usize) -> f64 {
    let tools = ex::Tools::locate(None).unwrap();
    let gpu = gfx::Gpu::new().unwrap();
    let mut v = ex::VideoSettings::preset(ex::Resolution::P1080, 9, 16, FPS);
    (v.width, v.height) = (w, h);
    let shared = Arc::new(p.clone());
    let frames = (SECS * FPS as i64) as u64;
    let chunk = 120u64;
    let chunks: Vec<(u64, u64)> = (0..frames).step_by(chunk as usize).map(|a| (a, (a + chunk).min(frames))).collect();
    let next = AtomicUsize::new(0);
    let fonts = cfg().font_dirs;
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let mut f = ex::ProjectFrames::new(&tools, &gpu, shared.clone(), dir, &v, &fonts);
                let mut buf = vec![0u8; ex::PixelFormat::Nv12.frame_len(w, h)];
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(a, b)) = chunks.get(i) else { break };
                    for n in a..b {
                        ex::FrameProducer::frame(&mut f, n, &mut buf).unwrap();
                    }
                }
            });
        }
    });
    t0.elapsed().as_secs_f64()
}

#[test]
#[ignore]
fn stage_produce_parallel() {
    let dir = work();
    let a = project(&base());
    for (w, h, tag) in [(1080, 1920, "1080"), (2160, 3840, "4K")] {
        for workers in [1, 2, 4, 8] {
            let t: Vec<f64> = (0..runs()).map(|_| produce(&a, &dir, w, h, workers)).collect();
            eprintln!("[stage] 只出画面 A-{tag} {workers} 线程：中位 {:.2} 秒（{:.0} 帧/秒），各次 {t:.2?}，负载 {}", median(t.clone()), 1800.0 / median(t.clone()), load());
        }
    }
    if let Some(v) = with_template(&dir) {
        let t: Vec<f64> = (0..runs()).map(|_| produce(&project(&v), &dir, 1080, 1920, 4)).collect();
        eprintln!("[stage] 只出画面 D-模板 4 线程：中位 {:.2} 秒，各次 {t:.2?}", median(t.clone()));
    }
}

struct Timed<'a, S> {
    inner: &'a mut S,
    video: Duration,
    template: Duration,
    other: Duration,
}

impl<S: gfx::Sources> gfx::Sources for Timed<'_, S> {
    fn frame(&mut self, gpu: &gfx::Gpu, layer: &Layer) -> Option<Arc<gfx::Image>> {
        let t = Instant::now();
        let r = self.inner.frame(gpu, layer);
        let slot = match &layer.source {
            yunxin_core::Source::Video { .. } => &mut self.video,
            yunxin_core::Source::Template { .. } => &mut self.template,
            _ => &mut self.other,
        };
        *slot += t.elapsed();
        r
    }
    fn image(&mut self, gpu: &gfx::Gpu, path: &str) -> Option<Arc<gfx::Image>> {
        let t = Instant::now();
        let r = self.inner.image(gpu, path);
        self.other += t.elapsed();
        r
    }
    fn text_file(&mut self, path: &str) -> Option<String> {
        self.inner.text_file(path)
    }
    fn handles_anim(&self, layer: &Layer, anim: &str) -> bool {
        self.inner.handles_anim(layer, anim)
    }
    fn matte(&mut self, gpu: &gfx::Gpu, layer: &Layer) -> Option<Arc<gfx::Image>> {
        self.inner.matte(gpu, layer)
    }
    fn face_points(&mut self, path: &str) -> Option<String> {
        self.inner.face_points(path)
    }
    fn font_file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.inner.font_file(path)
    }
}

fn breakdown(name: &str, p: &Project, dir: &Path, (w, h): (u32, u32)) {
    let tools = ex::Tools::locate(None).unwrap();
    let t0 = Instant::now();
    let gpu = gfx::Gpu::new().unwrap();
    let t_gpu = t0.elapsed();
    let t0 = Instant::now();
    let fonts = || {
        let mut f = yunxin_render_text::FontLib::new();
        f.load_system();
        for d in &cfg().font_dirs {
            f.load_dir(d, true);
        }
        f
    };
    let f1 = fonts();
    let t_fonts = t0.elapsed();
    let mut sources = yunxin_templates::gpu::TemplateSources::new(ex::MediaSources::new(&tools, dir, (w, h)), &gpu, f1, dir, (w, h));
    let mut renderer = gfx::ProjectRenderer::new(&gpu, fonts());
    renderer.set_frame_rate(Some(yunxin_core::Fps::new(FPS, 1)));
    let fps = yunxin_core::Fps::new(FPS, 1);
    let frames = (SECS * FPS as i64) as u64;
    let mut out = vec![0u8; ex::PixelFormat::Nv12.frame_len(w, h)];
    let (mut t_render, mut t_read, mut t_copy, mut t_read_only, mut n_read_only) = (Duration::ZERO, Duration::ZERO, Duration::ZERO, Duration::ZERO, 0u32);
    let mut timed = Timed { inner: &mut sources, video: Duration::ZERO, template: Duration::ZERO, other: Duration::ZERO };
    let all = Instant::now();
    for i in 0..frames {
        let a = Instant::now();
        renderer.render_at(p, fps.time_of(i as i64), (w, h), &mut timed).unwrap();
        timed.inner.inner.end_frame();
        if let Some(e) = timed.inner.error.take().or_else(|| timed.inner.inner.error.take()) {
            panic!("第 {i} 帧：{e}");
        }
        let b = Instant::now();
        let px = renderer.compositor().read_nv12().unwrap();
        let c = Instant::now();
        out.copy_from_slice(&px);
        let d = Instant::now();
        (t_render, t_read, t_copy) = (t_render + (b - a), t_read + (c - b), t_copy + (d - c));
        if i % 10 == 0 {
            let _ = renderer.compositor().read_nv12().unwrap();
            t_read_only += d.elapsed();
            n_read_only += 1;
        }
    }
    let total = all.elapsed().as_secs_f64() - t_read_only.as_secs_f64();
    let src = timed.video + timed.template + timed.other;
    let ro = t_read_only.as_secs_f64() / n_read_only as f64 * frames as f64;
    let s = |d: Duration| d.as_secs_f64();
    eprintln!(
        "[stage] 单线程逐帧 {name} {w}×{h}（负载 {}）：共 {total:.2} 秒 = {:.0} 帧/秒；显卡起步 {:.2} 秒，字体一份 {:.2} 秒\n    取素材 {:.2}（视频解码+上传 {:.2}，模板 {:.2}，别的 {:.2}）| 排版出命令 {:.2} | 等显卡合成+转NV12+读回 {:.2}（其中只转+读回约 {ro:.2}）| 拷进输出 {:.2}",
        load(),
        frames as f64 / total,
        s(t_gpu),
        s(t_fonts),
        s(src),
        s(timed.video),
        s(timed.template),
        s(timed.other),
        s(t_render) - s(src),
        s(t_read),
        s(t_copy),
    );
}

#[test]
#[ignore]
fn stage_breakdown() {
    let dir = work();
    let a = project(&base());
    for _ in 0..runs() {
        breakdown("A", &a, &dir, (1080, 1920));
    }
    for _ in 0..runs() {
        breakdown("A", &a, &dir, (2160, 3840));
    }
    if let Some(v) = with_template(&dir) {
        breakdown("D-模板", &project(&v), &dir, (1080, 1920));
    }
}

#[test]
#[ignore]
fn stage_decode() {
    let dir = work();
    let tools = ex::Tools::locate(None).unwrap();
    let src = yunxin_media::Source::open(&tools, &dir.join("src60.mp4")).unwrap();
    for (w, h) in [(1080u32, 1920u32), (2160, 3840)] {
        let (dw, dh) = src.info().video.as_ref().unwrap().fit_within(w, h);
        for hw in [true, false] {
            let mut t = Vec::new();
            for _ in 0..runs() {
                let opts = yunxin_media::FrameOpts { width: dw, height: dh, fps: None, format: yunxin_media::PixFmt::Nv12, hw };
                let mut f = yunxin_media::Frame { t: 0.0, width: 0, height: 0, format: yunxin_media::PixFmt::Nv12, data: Vec::new() };
                let a = Instant::now();
                let mut n = 0;
                for (from, to) in [(0.0, 30.0), (30.0, 60.0)] {
                    let mut it = src.frames(from, to, &opts).unwrap();
                    while it.read_into(&mut f).unwrap() {
                        n += 1;
                    }
                }
                assert!(n >= 1790, "{n}");
                t.push(a.elapsed().as_secs_f64());
            }
            eprintln!("[stage] 只解码 输出{w}×{h} 解成 {dw}×{dh} {}：中位 {:.2} 秒（{:.0} 帧/秒），各次 {t:.2?}，负载 {}", if hw { "硬解" } else { "软解" }, median(t.clone()), 1800.0 / median(t.clone()), load());
        }
    }
}

struct Pool(Arc<Vec<Vec<u8>>>);
impl ex::FrameProducer for Pool {
    fn format(&self) -> ex::PixelFormat {
        ex::PixelFormat::Nv12
    }
    fn frame(&mut self, i: u64, out: &mut [u8]) -> std::io::Result<()> {
        out.copy_from_slice(&self.0[i as usize % self.0.len()]);
        Ok(())
    }
}

fn pool_of(p: &Project, dir: &Path, w: u32, h: u32, n: u64) -> Arc<Vec<Vec<u8>>> {
    let tools = ex::Tools::locate(None).unwrap();
    let gpu = gfx::Gpu::new().unwrap();
    let mut v = ex::VideoSettings::preset(ex::Resolution::P1080, 9, 16, FPS);
    (v.width, v.height) = (w, h);
    let mut f = ex::ProjectFrames::new(&tools, &gpu, Arc::new(p.clone()), dir, &v, &[]);
    Arc::new((0..n).map(|k| {
        let mut b = vec![0u8; ex::PixelFormat::Nv12.frame_len(w, h)];
        ex::FrameProducer::frame(&mut f, k * 7 % 1800, &mut b).unwrap();
        b
    }).collect())
}

#[test]
#[ignore]
fn stage_encode() {
    let dir = work();
    let tools = ex::Tools::locate(None).unwrap();
    let a = project(&base());
    for (w, h, res, tag, n) in [(1080, 1920, ex::Resolution::P1080, "1080", 90u64), (2160, 3840, ex::Resolution::K4, "4K", 30)] {
        let pool = pool_of(&a, &dir, w, h, n);
        for workers in [1, 2, 4] {
            let mut t = Vec::new();
            let mut enc = String::new();
            for k in 0..runs() {
                let out = dir.join(format!("enc-{tag}-{workers}-{k}.mp4"));
                let _ = std::fs::remove_file(&out);
                let mut v = ex::VideoSettings::preset(res, 9, 16, FPS);
                (v.width, v.height) = (w, h);
                let job = ex::ExportJob { out: out.clone(), video: v, frames: 1800, audio: None, key: format!("enc{k}"), workers };
                let pool = pool.clone();
                let make = move || Ok(Box::new(Pool(pool.clone())) as Box<dyn ex::FrameProducer>);
                let at = Instant::now();
                let sum = ex::export(&tools, &job, &make, None, &Reporter::silent()).unwrap();
                t.push(at.elapsed().as_secs_f64());
                enc = format!("{} {} 段", sum.encoder, sum.chunks);
                let _ = std::fs::remove_file(&out);
            }
            eprintln!("[stage] 只编码 {tag} {workers} 线程（{enc}）：中位 {:.2} 秒（{:.0} 帧/秒），各次 {t:.2?}，负载 {}", median(t.clone()), 1800.0 / median(t.clone()), load());
        }
    }
}

#[test]
#[ignore]
fn stage_audio_verify_recheck() {
    let dir = work();
    let tools = ex::Tools::locate(None).unwrap();
    let a = Arc::new(project(&base()));
    for loud in [None, Some(-14.0)] {
        let mut t = Vec::new();
        for k in 0..runs() {
            let out = dir.join(format!("aud-{k}.m4a"));
            let _ = std::fs::remove_file(&out);
            let mut src = ex::ProjectAudio::new(&tools, a.clone(), &dir);
            let at = Instant::now();
            ex::export_audio(&tools, &mut src, SECS as u64 * 48_000, ex::AudioFormat::M4a, &ex::AudioSettings { bitrate_kbps: 192, loudness: loud }, &out, &Reporter::silent()).unwrap();
            t.push(at.elapsed().as_secs_f64());
            let _ = std::fs::remove_file(&out);
        }
        eprintln!("[stage] 只混音+编 AAC（响度 {loud:?}）：中位 {:.2} 秒，各次 {t:.2?}", median(t.clone()));
    }
    let mut t = Vec::new();
    for _ in 0..runs() {
        let at = Instant::now();
        let m = ex::build_mixer(&tools, &a, &dir).unwrap();
        t.push(at.elapsed().as_secs_f64());
        drop(m);
    }
    eprintln!("[stage] 其中只解码素材声音建混音器：中位 {:.2} 秒", median(t));
    let last = runs() - 1;
    for (tag, name, w, h) in [("1080", "A-1080", 1080, 1920), ("4K", "B-4K", 2160, 3840)] {
        let f = dir.join(format!("out-{name}-{last}.mp4"));
        assert!(f.is_file(), "缺少 {}，先跑 e2e", f.display());
        let e = ex::Expect { frames: 1800, fps: ex::Fps::new(FPS, 1), width: w, height: h, audio: true };
        let mut t = Vec::new();
        for _ in 0..runs() {
            let at = Instant::now();
            let bad = ex::verify(&tools, &f, &e).unwrap();
            t.push(at.elapsed().as_secs_f64());
            assert!(bad.iter().all(|b| b.contains("黑")), "{bad:?}");
        }
        let mut tp = Vec::new();
        for _ in 0..runs() {
            let at = Instant::now();
            ex::probe(&tools, &f).unwrap();
            tp.push(at.elapsed().as_secs_f64());
        }
        eprintln!("[stage] 只校验 {tag}：中位 {:.2} 秒（其中 ffprobe 数包 {:.2} 秒）", median(t), median(tp));
    }
    let cfg = cfg();
    let f = ["C2-打码不调色", "C-打码", "A-1080"].iter().map(|n| dir.join(format!("out-{n}-{last}.mp4"))).find(|f| f.is_file()).expect("没有可复查的成片");
    eprintln!("复查用的成片：{}", f.display());
    let mut det = cfg.yunet().expect("初始化人脸检测失败");
    {
        let mut t = Vec::new();
        for _ in 0..runs() {
            let at = Instant::now();
            let got = yunxin_vision::face::check_video_frame_ranges_boxes(&f, &[(0, 1800)], &mut det, &Reporter::silent()).unwrap();
            t.push(at.elapsed().as_secs_f64());
            eprintln!("    复查认出脸的帧 {}", got.len());
        }
        eprintln!("[stage] 只复查人脸 1800 帧（解码+找脸）：中位 {:.2} 秒（{:.0} 帧/秒），各次 {t:.2?}", median(t.clone()), 1800.0 / median(t.clone()));
    }
}

#[test]
#[ignore]
fn stage_startup() {
    let dir = work();
    let tools = ex::Tools::locate(None).unwrap();
    let a = Instant::now();
    let gpu = gfx::Gpu::new().unwrap();
    let t_gpu = a.elapsed();
    let v = ex::VideoSettings::preset(ex::Resolution::P1080, 9, 16, FPS);
    let fonts = cfg().font_dirs;
    let p = Arc::new(project(&base()));
    let mut t = Vec::new();
    for _ in 0..4 {
        let a = Instant::now();
        let f = ex::ProjectFrames::new(&tools, &gpu, p.clone(), &dir, &v, &fonts);
        t.push(a.elapsed().as_secs_f64());
        drop(f);
    }
    let a = Instant::now();
    let _ = ex::pick_encoder(&tools, ex::Codec::H264, ex::EncoderChoice::Auto);
    let t_pick = a.elapsed();
    let a = Instant::now();
    yunxin_media::probe(&tools, &dir.join("src60.mp4")).unwrap();
    let t_probe = a.elapsed();
    eprintln!("[stage] 起步：显卡 {:.2?}，每个出画面的（两份字体+渲染器）{t:.2?}，挑编码器（试 10 帧）{t_pick:.2?}，读一次素材信息 {t_probe:.2?}", t_gpu);
}
