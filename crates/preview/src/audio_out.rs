
use crate::clock::{Consumer, Shared};
use crate::RATE;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, OutputCallbackInfo, StreamConfig, SupportedBufferSize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const WANT_BUFFER: u32 = 256;

pub(crate) type Render = Arc<dyn Fn(&mut [f32], usize, f64, Instant) + Send + Sync>;

pub(crate) struct Opened {
    pub name: String,
    pub id: Option<String>,
    pub rate: u32,
    pub broken: Arc<AtomicBool>,
    pub _keep: Box<dyn Send>,
}

pub(crate) trait Backend: Send + 'static {
    fn default_device(&mut self) -> Option<String>;
    fn open(&mut self, render: Render) -> Result<Opened, String>;
}

pub(crate) struct AudioOut {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub device: Arc<Mutex<String>>,
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub(crate) fn start(shared: Arc<Shared>, consumer: Consumer, use_device: bool) -> AudioOut {
    start_with(shared, consumer, use_device.then(|| Box::new(Cpal) as Box<dyn Backend>), Duration::from_millis(500))
}

pub(crate) fn start_with(shared: Arc<Shared>, consumer: Consumer, backend: Option<Box<dyn Backend>>, check: Duration) -> AudioOut {
    let stop = Arc::new(AtomicBool::new(false));
    let device = Arc::new(Mutex::new(String::new()));
    let (s, d) = (stop.clone(), device.clone());
    let thread = std::thread::Builder::new()
        .name("preview-audio".into())
        .spawn(move || supervise(shared, Arc::new(Mutex::new(consumer)), backend, check, s, d))
        .expect("起音频线程");
    AudioOut { stop, thread: Some(thread), device }
}

fn supervise(shared: Arc<Shared>, cons: Arc<Mutex<Consumer>>, mut backend: Option<Box<dyn Backend>>, check: Duration, stop: Arc<AtomicBool>, device: Arc<Mutex<String>>) {
    let set_name = |s: String| *device.lock().unwrap() = s;
    let (sh, cs) = (shared.clone(), cons.clone());
    let render: Render = Arc::new(move |out, ch, rate, at| match cs.try_lock() {
        Ok(mut c) => c.fill(&sh, out, ch, rate, at),
        Err(_) => out.fill(0.0),
    });
    let mut open: Option<Opened> = None;
    let mut next_check = Instant::now();
    let mut tick = Instant::now();
    set_name("无（定时器）".into());
    while !stop.load(Ordering::Acquire) {
        if let Some(b) = backend.as_mut().filter(|_| Instant::now() >= next_check) {
            next_check = Instant::now() + check;
            let id = b.default_device();
            let stale = open.as_ref().is_none_or(|o| o.broken.load(Ordering::Acquire) || o.id != id);
            if stale {
                open = None;
                match b.open(render.clone()) {
                    Ok(o) => {
                        set_name(o.name.clone());
                        if shared.device_rate.swap(o.rate, Ordering::AcqRel) != o.rate {
                            shared.change(|_| {});
                        }
                        open = Some(o);
                    }
                    Err(e) => set_name(format!("无（{e}）")),
                }
            }
        }
        if open.is_some() {
            std::thread::sleep(check.min(Duration::from_millis(20)));
        } else {
            if shared.device_rate.swap(RATE, Ordering::AcqRel) != RATE {
                shared.change(|_| {});
            }
            let now = Instant::now();
            if now > tick + Duration::from_millis(50) {
                tick = now;
            }
            let mut buf = [0f32; 240 * 2];
            render(&mut buf, 2, RATE as f64, tick);
            tick += Duration::from_millis(5);
            std::thread::sleep(tick.saturating_duration_since(Instant::now()));
        }
    }
}

struct Cpal;

impl Backend for Cpal {
    fn default_device(&mut self) -> Option<String> {
        cpal::default_host().default_output_device().and_then(|d| d.id().ok()).map(|id| id.to_string())
    }

    fn open(&mut self, render: Render) -> Result<Opened, String> {
        let dev = cpal::default_host().default_output_device().ok_or("没有输出设备")?;
        let name = dev.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "默认输出".into());
        let def = dev.default_output_config().map_err(|e| e.to_string())?;
        let channels = def.channels();
        let has48 = dev
            .supported_output_configs()
            .map(|mut it| it.any(|c| c.channels() == channels && c.min_sample_rate() <= RATE && RATE <= c.max_sample_rate()))
            .unwrap_or(false);
        let rate = if has48 { RATE } else { def.sample_rate() };
        let fixed = match def.buffer_size() {
            SupportedBufferSize::Range { min, max } if (*min..=*max).contains(&WANT_BUFFER) => BufferSize::Fixed(WANT_BUFFER),
            _ => BufferSize::Default,
        };
        let broken = Arc::new(AtomicBool::new(false));
        let mut last = String::new();
        for buffer_size in [fixed, BufferSize::Default] {
            let cfg = StreamConfig { channels, sample_rate: rate, buffer_size };
            let (r, br) = (render.clone(), broken.clone());
            let ch = channels as usize;
            let data = move |out: &mut [f32], info: &OutputCallbackInfo| {
                let ts = info.timestamp();
                let lat = ts.playback.checked_duration_since(ts.callback).unwrap_or_default();
                r(out, ch, rate as f64, Instant::now() + lat);
            };
            let err = move |e: cpal::Error| match e.kind() {
                ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
                _ => br.store(true, Ordering::Release),
            };
            match dev.build_output_stream::<f32, _, _>(cfg, data, err, None) {
                Ok(s) => {
                    s.play().map_err(|e| e.to_string())?;
                    let id = dev.id().ok().map(|i| i.to_string());
                    return Ok(Opened { name, id, rate, broken, _keep: Box::new(s) });
                }
                Err(e) => last = e.to_string(),
            }
        }
        Err(last)
    }
}
