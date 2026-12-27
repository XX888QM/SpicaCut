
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{pipe, Fed};
    use crate::SECOND;

    #[derive(Default)]
    struct MockState {
        id: Option<String>,
        rate: u32,
        fail: bool,
        opens: usize,
        broken: Option<Arc<AtomicBool>>,
        frames: usize,
    }
    struct Mock(Arc<Mutex<MockState>>);
    struct Running(Arc<AtomicBool>);
    impl Drop for Running {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    impl Backend for Mock {
        fn default_device(&mut self) -> Option<String> {
            self.0.lock().unwrap().id.clone()
        }
        fn open(&mut self, render: Render) -> Result<Opened, String> {
            let mut s = self.0.lock().unwrap();
            if s.fail || s.id.is_none() {
                return Err("假声卡开不了".into());
            }
            s.opens += 1;
            let broken = Arc::new(AtomicBool::new(false));
            s.broken = Some(broken.clone());
            let (rate, stop, st) = (s.rate, Arc::new(AtomicBool::new(false)), self.0.clone());
            let st2 = stop.clone();
            std::thread::spawn(move || {
                let n = rate as usize / 200;
                let mut buf = vec![0f32; n * 2];
                while !st2.load(Ordering::Acquire) {
                    render(&mut buf, 2, rate as f64, Instant::now());
                    st.lock().unwrap().frames += n;
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            Ok(Opened { name: s.id.clone().unwrap(), id: s.id.clone(), rate, broken, _keep: Box::new(Running(stop)) })
        }
    }

    fn wait(mut ok: impl FnMut() -> bool, what: &str) {
        let t0 = Instant::now();
        while !ok() {
            assert!(t0.elapsed() < Duration::from_secs(3), "等超时：{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn follows_default_device_changes_breaks_and_failures() {
        let state = Arc::new(Mutex::new(MockState { id: Some("耳机".into()), rate: 48_000, ..Default::default() }));
        let shared = Arc::new(Shared::new(60 * SECOND));
        let (mut feeder, consumer) = pipe(8, crate::silence());
        let out = start_with(shared.clone(), consumer, Some(Box::new(Mock(state.clone()))), Duration::from_millis(20));
        let stop = Arc::new(AtomicBool::new(false));
        let (sh, st) = (shared.clone(), stop.clone());
        let feed = std::thread::spawn(move || {
            while !st.load(Ordering::Acquire) {
                if feeder.step(&sh) != Fed::Pushed {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        });
        shared.change(|t| t.playing = true);
        wait(|| *out.device.lock().unwrap() == "耳机", "开第一个设备");
        wait(|| shared.now() > 50_000, "时钟跟着假声卡走");

        {
            let mut s = state.lock().unwrap();
            (s.id, s.rate) = (Some("音箱".into()), 44_100);
        }
        wait(|| *out.device.lock().unwrap() == "音箱", "换到新默认设备");
        assert_eq!(shared.device_rate.load(Ordering::Relaxed), 44_100);
        let p = shared.now();
        wait(|| shared.now() > p + 50_000, "换设备后时钟接着走");

        let opens = state.lock().unwrap().opens;
        state.lock().unwrap().broken.as_ref().unwrap().store(true, Ordering::Release);
        wait(|| state.lock().unwrap().opens > opens, "流坏了重开");

        {
            let mut s = state.lock().unwrap();
            (s.id, s.fail) = (None, true);
        }
        wait(|| out.device.lock().unwrap().starts_with("无"), "退回定时器");
        let frames = state.lock().unwrap().frames;
        let p = shared.now();
        wait(|| shared.now() > p + 50_000, "定时器带着时钟走");
        std::thread::sleep(Duration::from_millis(30));
        assert!(state.lock().unwrap().frames <= frames + 2 * 240, "旧流关掉了，不再要数据");
        assert_eq!(shared.device_rate.load(Ordering::Relaxed), RATE);

        {
            let mut s = state.lock().unwrap();
            (s.id, s.fail, s.rate) = (Some("耳机".into()), false, 48_000);
        }
        wait(|| *out.device.lock().unwrap() == "耳机", "设备回来又用上");
        stop.store(true, Ordering::Release);
        feed.join().unwrap();
        drop(out);
    }
}
