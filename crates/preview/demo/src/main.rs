
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{http, Manager, State};
use yunxin_preview::{AudioSource, Fps, Frame, FrameSink, FrameSource, GpuContext, NativeSurface, Player, PlayerConfig, Us, Want, RATE, SECOND};

const DURATION: Us = 10 * SECOND;

struct Synth;

impl FrameSource for Synth {
    fn frame_at(&self, t: Us, _: Want, max_w: u32, max_h: u32) -> Result<Frame, String> {
        let s = (max_w as f64 / 1080.0).min(max_h as f64 / 1920.0).min(1.0);
        let (w, h) = (((1080.0 * s) as usize).max(2), ((1920.0 * s) as usize).max(2));
        let secs = t as f64 / SECOND as f64;
        let bar = ((secs % 2.0) / 2.0 * w as f64) as usize;
        let flash = secs % 1.0 < 0.1;
        let mut rgba = vec![0u8; w * h * 4];
        for (y, row) in rgba.chunks_exact_mut(w * 4).enumerate() {
            let v = y as f64 / h as f64;
            let c = [(128.0 + 100.0 * (secs + v * 3.0).sin()) as u8, (128.0 + 100.0 * (secs * 1.3 + v * 2.0 + 2.0).sin()) as u8, (128.0 + 100.0 * (secs * 0.7 + 4.0).sin()) as u8, 255];
            let in_box = flash && (h / 2 - h / 8..h / 2 + h / 8).contains(&y);
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let white = (bar..bar + w / 27).contains(&x) || (in_box && (w / 2 - w / 4..w / 2 + w / 4).contains(&x));
                p.copy_from_slice(if white { &[255; 4] } else { &c });
            }
        }
        Ok(Frame::from_rgba(w as u32, h as u32, rgba))
    }
}

struct RenderSynth {
    ctx: GpuContext,
    comp: Mutex<yunxin_render::Compositor>,
    pool: yunxin_preview::TexturePool,
}

impl FrameSource for RenderSynth {
    fn frame_at(&self, t: Us, _: Want, max_w: u32, max_h: u32) -> Result<Frame, String> {
        use yunxin_render::{Background, Layer, Source};
        let s = (max_w as f32 / 1080.0).min(max_h as f32 / 1920.0).min(1.0);
        let (w, h) = (((1080.0 * s) as u32).max(2), ((1920.0 * s) as u32).max(2));
        let (wf, hf) = (w as f32, h as f32);
        let secs = t as f32 / SECOND as f32;
        let mut f = yunxin_render::Frame::new(w, h);
        f.background = Background::Color([0.5 + 0.4 * secs.sin(), 0.5 + 0.4 * (secs * 1.3 + 2.0).sin(), 0.5 + 0.4 * (secs * 0.7 + 4.0).sin(), 1.0]);
        let bar = (secs % 2.0) / 2.0 * wf;
        f.layers.push(Layer::new(Source::Solid([1.0; 4]), [wf / 27.0, hf], [bar + wf / 54.0, hf / 2.0]));
        if secs % 1.0 < 0.1 {
            f.layers.push(Layer::new(Source::Solid([1.0; 4]), [wf / 2.0, hf / 4.0], [wf / 2.0, hf / 2.0]));
        }
        let mut c = self.comp.lock().unwrap();
        c.render(&f).map_err(|e| e.to_string())?;
        let out = c.output().ok_or("没出画面")?;
        let f = self.pool.frame(&self.ctx.device, out.width(), out.height(), out.format());
        let mut enc = self.ctx.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_texture(out.as_image_copy(), f.texture.as_ref().unwrap().as_image_copy(), out.size());
        self.ctx.queue.submit([enc.finish()]);
        Ok(f)
    }
}

fn tone() -> Box<dyn AudioSource> {
    Box::new(|start: i64, out: &mut [f32]| {
        for (k, f) in out.chunks_mut(2).enumerate() {
            let n = (start + k as i64).max(0);
            let t = n as f64 / RATE as f64;
            let mut v = 0.08 * (t * 440.0 * std::f64::consts::TAU).sin();
            if t % 1.0 < 0.1 {
                v += 0.25 * (t * 1000.0 * std::f64::consts::TAU).sin();
            }
            f[0] = v as f32;
            f[1] = v as f32;
        }
    })
}

fn now_us() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_micros() as u64
}

#[derive(Default)]
struct Stats {
    lat_ms: Mutex<Vec<f64>>,
    drawn: AtomicU64,
}

#[derive(Default)]
struct Latest {
    slot: Mutex<Option<(u64, Arc<Frame>, u64)>>,
    cv: Condvar,
}

impl FrameSink for Latest {
    fn present(&self, f: &Arc<Frame>, _: Us, _: bool) {
        let mut s = self.slot.lock().unwrap();
        let seq = s.as_ref().map_or(0, |x| x.0) + 1;
        *s = Some((seq, f.clone(), now_us()));
        self.cv.notify_all();
    }
}

#[derive(Default)]
struct Native {
    surface: Mutex<Option<Arc<NativeSurface>>>,
    stats: Arc<Stats>,
}

impl FrameSink for Native {
    fn present(&self, f: &Arc<Frame>, t: Us, full: bool) {
        let Some(s) = self.surface.lock().unwrap().clone() else { return };
        let t0 = Instant::now();
        s.present(f, t, full);
        self.stats.lat_ms.lock().unwrap().push(t0.elapsed().as_secs_f64() * 1000.0);
        self.stats.drawn.fetch_add(1, Ordering::Relaxed);
    }
}

struct App {
    mode: String,
    gpu: Option<GpuContext>,
    player: Player,
    native: Arc<Native>,
    stats: Arc<Stats>,
}

#[tauri::command]
fn get_mode(st: State<'_, Arc<App>>) -> String {
    st.mode.clone()
}

#[tauri::command]
fn rect(app: tauri::AppHandle, st: State<'_, Arc<App>>, x: f64, y: f64, w: f64, h: f64, vh: f64) {
    if let Some(s) = st.native.surface.lock().unwrap().clone() {
        let _ = app.run_on_main_thread(move || {
            let _ = s.set_rect(x, y, w, h, vh);
        });
    }
}

#[tauri::command]
fn control(st: State<'_, Arc<App>>, action: String, value: f64) {
    let p = &st.player;
    let t = (value * SECOND as f64) as Us;
    match action.as_str() {
        "toggle" => p.toggle(),
        "play" => p.play(),
        "pause" => p.pause(),
        "seek" => p.seek(t),
        "scrub" => p.scrub(t),
        "scrub_end" => p.scrub_end(),
        "rate" => p.set_rate(value),
        "keep_pitch" => p.set_keep_pitch(value > 0.0),
        "scrub_audio" => p.set_scrub_audio(value > 0.0),
        "loop" => p.set_loop((value > 0.0).then_some((0, DURATION))),
        _ => {}
    }
}

#[tauri::command]
fn status(st: State<'_, Arc<App>>) -> yunxin_preview::Status {
    st.player.status()
}

#[tauri::command]
fn report(st: State<'_, Arc<App>>, lat: Vec<f64>, drawn: u64) {
    st.stats.lat_ms.lock().unwrap().extend(lat);
    st.stats.drawn.fetch_add(drawn, Ordering::Relaxed);
}

fn frame_response(latest: &Latest, kind: &str, after: u64) -> http::Response<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_millis(200);
    let mut s = latest.slot.lock().unwrap();
    while s.as_ref().is_none_or(|x| x.0 <= after) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return http::Response::builder().status(204).header("Access-Control-Allow-Origin", "*").body(Vec::new()).unwrap();
        }
        s = latest.cv.wait_timeout(s, left).unwrap().0;
    }
    let (seq, f, t) = s.clone().unwrap();
    drop(s);
    let body = if kind == "jpeg" {
        let mut out = Vec::with_capacity(f.rgba.len() / 8);
        jpeg_encoder::Encoder::new(&mut out, 80).encode(&f.rgba, f.width as u16, f.height as u16, jpeg_encoder::ColorType::Rgba).unwrap();
        out
    } else {
        f.rgba.clone()
    };
    http::Response::builder()
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Expose-Headers", "x-w, x-h, x-seq, x-t")
        .header("Content-Type", if kind == "jpeg" { "image/jpeg" } else { "application/octet-stream" })
        .header("x-w", f.width.to_string())
        .header("x-h", f.height.to_string())
        .header("x-seq", seq.to_string())
        .header("x-t", t.to_string())
        .body(body)
        .unwrap()
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn main() {
    let mode = std::env::var("YX_MODE").unwrap_or_else(|_| "native".into());
    let bench: Option<u64> = std::env::var("YX_BENCH").ok().and_then(|s| s.parse().ok());
    let stats = Arc::new(Stats::default());
    let native = Arc::new(Native { surface: Mutex::new(None), stats: stats.clone() });
    let latest = Arc::new(Latest::default());
    let gpu = (mode == "gpu").then(|| GpuContext::new().expect("开 GPU"));
    let sink: Arc<dyn FrameSink> = if mode == "native" || mode == "gpu" { native.clone() } else { latest.clone() };
    let source: Arc<dyn FrameSource> = match &gpu {
        Some(ctx) => {
            let rg = yunxin_render::Gpu::from_device(ctx.device.clone(), ctx.queue.clone());
            Arc::new(RenderSynth { ctx: ctx.clone(), comp: Mutex::new(yunxin_render::Compositor::new(&rg)), pool: Default::default() })
        }
        None => Arc::new(Synth),
    };
    let cfg = PlayerConfig { fps: Fps::new(30, 1), full_size: (1080, 1920), preview_size: (1080, 1920), duration: DURATION, ..Default::default() };
    let player = Player::new(cfg, source, tone(), sink);
    let app_state = Arc::new(App { mode: mode.clone(), gpu, player, native, stats });
    let for_protocol = latest.clone();
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("yxframe", move |_ctx, req, responder| {
            let latest = for_protocol.clone();
            let kind = req.uri().path().trim_start_matches('/').to_string();
            let after = req.uri().query().and_then(|q| q.strip_prefix("after=")).and_then(|v| v.parse().ok()).unwrap_or(0);
            std::thread::spawn(move || responder.respond(frame_response(&latest, &kind, after)));
        })
        .manage(app_state.clone())
        .invoke_handler(tauri::generate_handler![get_mode, rect, control, status, report])
        .setup(move |app| {
            let win = app.get_webview_window("main").expect("main 窗口");
            if app_state.mode == "native" || app_state.mode == "gpu" {
                let st = app_state.clone();
                win.with_webview(move |w| {
                    match unsafe { NativeSurface::attach(w.inner(), false, st.gpu.as_ref()) } {
                        Ok(s) => *st.native.surface.lock().unwrap() = Some(s),
                        Err(e) => eprintln!("挂原生图层失败：{e}"),
                    }
                })?;
            }
            if let Some(secs) = bench {
                let st = app_state.clone();
                let handle = app.handle().clone();
                let win2 = win.clone();
                if std::env::var("YX_RESIZE").is_ok() {
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(5));
                        let _ = win2.set_size(tauri::LogicalSize::new(900.0, 700.0));
                        let _ = win2.eval("player.style.width='300px';player.style.height='260px'");
                    });
                }
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    st.player.set_loop(Some((0, DURATION)));
                    st.player.play();
                    std::thread::sleep(Duration::from_millis(1500));
                    let s0 = st.player.status();
                    st.stats.lat_ms.lock().unwrap().clear();
                    st.stats.drawn.store(0, Ordering::Relaxed);
                    let t0 = Instant::now();
                    std::thread::sleep(Duration::from_secs(secs));
                    let el = t0.elapsed().as_secs_f64();
                    let s1 = st.player.status();
                    let mut lat = st.stats.lat_ms.lock().unwrap().clone();
                    let line = serde_json::json!({
                        "mode": st.mode,
                        "seconds": el,
                        "engine_fps": (s1.presented - s0.presented) as f64 / el,
                        "dropped": s1.dropped - s0.dropped,
                        "screen_fps": st.stats.drawn.load(Ordering::Relaxed) as f64 / el,
                        "lat_p50_ms": pct(&mut lat, 0.5),
                        "lat_p95_ms": pct(&mut lat, 0.95),
                        "lat_max_ms": pct(&mut lat, 1.0),
                        "audio": s1.audio_device,
                    });
                    println!("BENCH {line}");
                    handle.exit(0);
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("运行 Tauri");
}
