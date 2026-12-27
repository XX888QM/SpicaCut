
use crate::audio_out::{self, AudioOut};
use crate::cache::{Entry, FrameCache};
use crate::clock::{pipe, Fed, Shared, Transport};
use crate::{AudioSource, FrameSink, FrameSource, Fps, Us, Want, SECOND};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct PlayerConfig {
    pub fps: Fps,
    pub full_size: (u32, u32),
    pub preview_size: (u32, u32),
    pub duration: Us,
    pub workers: usize,
    pub cache_bytes: usize,
    pub ahead: usize,
    pub around: usize,
    pub audio_device: bool,
    pub audio_chunks: usize,
    pub video_delay: Us,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        PlayerConfig {
            fps: Fps::new(30, 1),
            full_size: (1080, 1920),
            preview_size: (540, 960),
            duration: 0,
            workers: 2,
            cache_bytes: 512 << 20,
            ahead: 15,
            around: 3,
            audio_device: true,
            audio_chunks: 8,
            video_delay: 16_667,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub pos: Us,
    pub playing: bool,
    pub scrubbing: bool,
    pub rate: f64,
    pub looping: Option<(Us, Us)>,
    pub duration: Us,
    pub presented: u64,
    pub dropped: u64,
    pub cached_frames: usize,
    pub cache_mb: f64,
    pub audio_device: String,
    pub error: Option<String>,
}

type Listener = Box<dyn Fn(&Status) + Send + Sync>;

struct Sched {
    cache: FrameCache,
    inflight: HashSet<(i64, bool)>,
    edit_gen: u64,
    preview_gen: u64,
    cfg: PlayerConfig,
}

struct Inner {
    shared: Arc<Shared>,
    sched: Mutex<Sched>,
    work: Condvar,
    source: RwLock<Arc<dyn FrameSource>>,
    sink: RwLock<Arc<dyn FrameSink>>,
    pending_audio: Mutex<Option<Box<dyn AudioSource>>>,
    listener: RwLock<Option<Listener>>,
    stop: AtomicBool,
    reshow: AtomicBool,
    presented: AtomicU64,
    dropped: AtomicU64,
    error: Mutex<Option<String>>,
    device: Arc<Mutex<String>>,
}

pub struct Player {
    inner: Arc<Inner>,
    threads: Vec<JoinHandle<()>>,
    _audio: AudioOut,
}

impl Player {
    pub fn new(cfg: PlayerConfig, source: Arc<dyn FrameSource>, audio: Box<dyn AudioSource>, sink: Arc<dyn FrameSink>) -> Player {
        Self::new_with_initial_still_delay(cfg, source, audio, sink, Duration::ZERO)
    }

    pub fn new_with_initial_still_delay(cfg: PlayerConfig, source: Arc<dyn FrameSource>, audio: Box<dyn AudioSource>, sink: Arc<dyn FrameSink>, delay: Duration) -> Player {
        let shared = Arc::new(Shared::new(cfg.duration));
        let (mut feeder, consumer) = pipe(cfg.audio_chunks, crate::silence());
        let audio_out = audio_out::start(shared.clone(), consumer, cfg.audio_device);
        let inner = Arc::new(Inner {
            shared: shared.clone(),
            sched: Mutex::new(Sched { cache: FrameCache::new(cfg.cache_bytes), inflight: HashSet::new(), edit_gen: 0, preview_gen: 0, cfg: cfg.clone() }),
            work: Condvar::new(),
            source: RwLock::new(source),
            sink: RwLock::new(sink),
            pending_audio: Mutex::new(Some(audio)),
            listener: RwLock::new(None),
            stop: AtomicBool::new(false),
            reshow: AtomicBool::new(false),
            presented: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            error: Mutex::new(None),
            device: audio_out.device.clone(),
        });
        let mut threads = Vec::new();
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| std::thread::Builder::new().name(name.into()).spawn(f).expect("起预览线程");
        let i = inner.clone();
        threads.push(spawn(
            "preview-feed",
            Box::new(move || {
                while !i.stop.load(Ordering::Acquire) {
                    if let Some(a) = i.pending_audio.lock().unwrap().take() {
                        feeder.set_source(a);
                    }
                    match feeder.step(&i.shared) {
                        Fed::Pushed => {}
                        Fed::Full => std::thread::sleep(Duration::from_millis(2)),
                        Fed::Idle | Fed::Ended => {
                            let g = i.shared.t.lock().unwrap();
                            if !i.stop.load(Ordering::Acquire) {
                                let _ = i.shared.wake.wait_timeout(g, Duration::from_millis(10));
                            }
                        }
                    }
                }
            }),
        ));
        for _ in 0..cfg.workers.max(1) {
            let i = inner.clone();
            threads.push(spawn("preview-decode", Box::new(move || worker(&i, delay))));
        }
        let i = inner.clone();
        threads.push(spawn("preview-present", Box::new(move || presenter(&i))));
        Player { inner, threads, _audio: audio_out }
    }

    pub fn play(&self) {
        self.inner.shared.change(|t| {
            if t.rate > 0.0 && t.pos >= t.duration - 1000 {
                t.pos = t.looping.map_or(0, |l| l.0);
            } else if t.rate < 0.0 && t.pos <= 1000 {
                t.pos = t.looping.map_or(t.duration, |l| l.1);
            }
            t.playing = true;
            t.scrubbing = false;
        });
    }

    pub fn pause(&self) {
        self.inner.shared.change(|t| t.playing = false);
    }

    pub fn toggle(&self) {
        if self.inner.shared.t.lock().unwrap().playing {
            self.pause()
        } else {
            self.play()
        }
    }

    pub fn seek(&self, t: Us) {
        self.inner.shared.change(|x| {
            x.pos = t;
            x.scrubbing = false;
        });
    }

    pub fn scrub(&self, t: Us) {
        self.inner.shared.change(|x| {
            x.pos = t;
            x.playing = false;
            x.scrubbing = true;
        });
    }

    pub fn scrub_end(&self) {
        self.inner.shared.change(|x| x.scrubbing = false);
    }

    pub fn set_rate(&self, rate: f64) {
        self.inner.shared.change(|t| t.rate = if rate.is_finite() { rate } else { 1.0 });
    }

    pub fn set_keep_pitch(&self, on: bool) {
        self.inner.shared.keep_pitch.store(on, Ordering::Relaxed);
        self.inner.shared.change(|_| {});
    }

    pub fn set_scrub_audio(&self, on: bool) {
        self.inner.shared.scrub_audio.store(on, Ordering::Relaxed);
    }

    pub fn set_loop(&self, range: Option<(Us, Us)>) {
        self.inner.shared.change(|t| t.looping = range.filter(|(a, b)| b > a));
    }

    pub fn set_duration(&self, d: Us) {
        self.inner.sched.lock().unwrap().cfg.duration = d;
        self.inner.shared.change(|t| t.duration = d.max(0));
    }

    pub fn set_stage(&self, fps: Fps, full_size: (u32, u32), preview_size: (u32, u32)) {
        let mut s = self.inner.sched.lock().unwrap();
        s.cfg.fps = fps;
        s.cfg.full_size = full_size;
        s.cfg.preview_size = preview_size;
        s.edit_gen += 1;
        s.preview_gen += 1;
        s.cache.clear();
        drop(s);
        self.reshow();
    }

    pub fn set_preview_size(&self, w: u32, h: u32) {
        let mut s = self.inner.sched.lock().unwrap();
        let (w, h) = (w.max(16).min(s.cfg.full_size.0), h.max(16).min(s.cfg.full_size.1));
        if s.cfg.preview_size != (w, h) {
            s.cfg.preview_size = (w, h);
            s.preview_gen += 1;
            s.cache.clear_preview();
            drop(s);
            self.reshow();
        }
    }

    pub fn set_source(&self, source: Arc<dyn FrameSource>) {
        *self.inner.source.write().unwrap() = source;
        self.invalidate_all();
    }

    pub fn set_sink(&self, sink: Arc<dyn FrameSink>) {
        *self.inner.sink.write().unwrap() = sink;
        self.reshow();
    }

    pub fn reshow(&self) {
        self.inner.reshow.store(true, Ordering::Release);
        drop(self.inner.shared.t.lock().unwrap());
        self.inner.shared.wake.notify_all();
        self.inner.work.notify_all();
    }

    pub fn stop_now(&self) {
        self.inner.stop.store(true, Ordering::Release);
        drop(self.inner.shared.t.lock().unwrap());
        self.inner.shared.wake.notify_all();
        self.inner.work.notify_all();
    }

    pub fn set_audio(&self, audio: Box<dyn AudioSource>) {
        *self.inner.pending_audio.lock().unwrap() = Some(audio);
        self.inner.shared.change(|_| {});
    }

    pub fn invalidate(&self, a: Us, b: Us) {
        let mut s = self.inner.sched.lock().unwrap();
        let fps = s.cfg.fps;
        s.edit_gen += 1;
        s.cache.invalidate(fps.frame_of(a), fps.frame_of(b));
        drop(s);
        self.inner.reshow.store(true, Ordering::Release);
        self.inner.work.notify_all();
    }

    pub fn invalidate_all(&self) {
        let mut s = self.inner.sched.lock().unwrap();
        s.edit_gen += 1;
        s.cache.clear();
        drop(s);
        self.inner.reshow.store(true, Ordering::Release);
        self.inner.work.notify_all();
    }

    pub fn status(&self) -> Status {
        status(&self.inner)
    }

    pub fn on_status(&self, f: impl Fn(&Status) + Send + Sync + 'static) {
        *self.inner.listener.write().unwrap() = Some(Box::new(f));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop_now();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn status(i: &Inner) -> Status {
    let t = i.shared.t.lock().unwrap().clone();
    let pos = i.shared.now();
    let s = i.sched.lock().unwrap();
    Status {
        pos,
        playing: t.playing,
        scrubbing: t.scrubbing,
        rate: t.rate,
        looping: t.looping,
        duration: t.duration,
        presented: i.presented.load(Ordering::Relaxed),
        dropped: i.dropped.load(Ordering::Relaxed),
        cached_frames: s.cache.len(),
        cache_mb: s.cache.bytes() as f64 / 1048576.0,
        audio_device: i.device.lock().unwrap().clone(),
        error: i.error.lock().unwrap().clone(),
    }
}

fn stride(rate: f64) -> i64 {
    rate.abs().round().max(1.0) as i64
}

struct Job {
    frame: i64,
    full: bool,
    want: Want,
    edit_gen: u64,
    preview_gen: u64,
}

impl Sched {
    fn last_frame(&self) -> i64 {
        self.cfg.fps.frame_of(self.cfg.duration - 1).max(0)
    }

    fn missing(&self, f: i64, full: bool) -> bool {
        let have = self.cache.get(f).is_some_and(|e| !full || e.full);
        !have && !self.inflight.contains(&(f, full)) && !self.inflight.contains(&(f, true))
    }

    fn next_job(&self, t: &Transport, pos: Us) -> Option<Job> {
        let fps = self.cfg.fps;
        let last = self.last_frame();
        let cur = fps.frame_of(pos).clamp(0, last);
        let job = |frame, full, want| Some(Job { frame, full, want, edit_gen: self.edit_gen, preview_gen: self.preview_gen });
        if t.playing {
            let dir = if t.rate < 0.0 { -1 } else { 1 };
            let fu = fps.frame_us() * stride(t.rate) * dir;
            for k in 0..self.cfg.ahead as i64 {
                let mut x = pos + k * fu;
                if let Some((a, b)) = t.looping {
                    let len = (b - a).max(1);
                    if x >= b {
                        x = a + (x - b) % len;
                    } else if x < a && dir < 0 {
                        x = b - 1 - (a - x) % len;
                    }
                }
                let f = fps.frame_of(x);
                if !(0..=last).contains(&f) {
                    break;
                }
                if self.missing(f, false) {
                    return job(f, false, if dir < 0 { Want::Reverse } else { Want::Play });
                }
            }
            return None;
        }
        if !t.scrubbing && self.missing(cur, true) {
            return job(cur, true, Want::Still);
        }
        for k in 0..=self.cfg.around as i64 {
            for f in [cur + k, cur - k] {
                if (0..=last).contains(&f) && self.missing(f, false) {
                    return job(f, false, Want::Scrub);
                }
            }
        }
        None
    }
}

fn worker(i: &Inner, delay: Duration) {
    if !delay.is_zero() {
        let t = i.shared.t.lock().unwrap();
        drop(i.shared.wake.wait_timeout_while(t, delay, |t| !i.stop.load(Ordering::Acquire) && !t.playing && !t.scrubbing).unwrap());
    }
    while !i.stop.load(Ordering::Acquire) {
        let (t, pos) = {
            let t = i.shared.t.lock().unwrap();
            (t.clone(), i.shared.audible_locked(&t, Instant::now()))
        };
        let mut s = i.sched.lock().unwrap();
        let Some(job) = s.next_job(&t, pos) else {
            if !i.stop.load(Ordering::Acquire) {
                let _ = i.work.wait_timeout(s, Duration::from_millis(10));
            }
            continue;
        };
        if i.stop.load(Ordering::Acquire) {
            break;
        }
        s.inflight.insert((job.frame, job.full));
        let (mw, mh) = if job.full { s.cfg.full_size } else { s.cfg.preview_size };
        let at = s.cfg.fps.time_of(job.frame);
        drop(s);
        let src = i.source.read().unwrap().clone();
        let v0 = src.version();
        let r = src.frame_at(at, job.want, mw, mh);
        if i.stop.load(Ordering::Acquire) {
            i.sched.lock().unwrap().inflight.remove(&(job.frame, job.full));
            break;
        }
        *i.error.lock().unwrap() = match &r {
            Err(e) => Some(format!("第 {} 帧画不出来：{e}", job.frame)),
            Ok(_) => src.problem(),
        };
        let mut s = i.sched.lock().unwrap();
        s.inflight.remove(&(job.frame, job.full));
        if s.edit_gen == job.edit_gen && (job.full || s.preview_gen == job.preview_gen) && src.version() == v0 {
            let head = s.cfg.fps.frame_of(pos);
            s.cache.insert(job.frame, Entry { frame: r.ok().map(Arc::new), full: job.full }, head);
            if t.playing && t.looping.is_none() {
                let behind = 2 * SECOND / s.cfg.fps.frame_us().max(1);
                let reach = (s.cfg.ahead as i64 + 2) * stride(t.rate);
                let (lo, hi) = if t.rate > 0.0 { (head - behind, head + reach) } else { (head - reach, head + behind) };
                s.cache.keep_only(lo, hi);
            }
        }
        drop(s);
        i.shared.wake.notify_all();
    }
}

fn presenter(i: &Inner) {
    let mut shown: Option<(i64, bool)> = None;
    let mut last_f = i64::MIN;
    let mut last_missed = i64::MIN;
    let mut last_present = Instant::now();
    let mut last_status = Instant::now();
    let mut last_gen = 0;
    let mut present_fails: u32 = 0;
    let mut last_version = i.source.read().unwrap().version();
    while !i.stop.load(Ordering::Acquire) {
        let (t, pos) = {
            let t = i.shared.t.lock().unwrap();
            (t.clone(), i.shared.audible_locked(&t, Instant::now()))
        };
        let at_end = if t.rate > 0.0 { pos >= t.duration - 1000 } else { pos <= 1000 };
        if t.playing && t.looping.is_none() && i.shared.ended_gen.load(Ordering::Acquire) == t.gen && at_end {
            i.shared.change(|x| {
                x.playing = false;
                x.pos = if x.rate > 0.0 { x.duration } else { 0 };
            });
            continue;
        }
        let v = i.source.read().unwrap().version();
        if v != last_version {
            last_version = v;
            {
                let mut s = i.sched.lock().unwrap();
                s.edit_gen += 1;
                s.preview_gen += 1;
                s.cache.clear();
            }
            shown = None;
            present_fails = 0;
            i.work.notify_all();
        }
        if i.reshow.swap(false, Ordering::AcqRel) {
            shown = None;
            present_fails = 0;
        }
        let (fps, delay, last) = {
            let s = i.sched.lock().unwrap();
            (s.cfg.fps, s.cfg.video_delay, s.last_frame())
        };
        let look = if t.playing { pos + (delay as f64 * t.rate) as Us } else { pos };
        let f = fps.frame_of(look.min(t.duration - 1)).clamp(0, last);
        if f != last_f {
            last_f = f;
            i.work.notify_all();
        }
        let pick = {
            let s = i.sched.lock().unwrap();
            if s.cfg.fps != fps { continue; }
            let get = |k: i64| s.cache.get(k).and_then(|e| e.frame.clone().map(|fr| (k, fr, e.full)));
            if t.playing {
                let dir = if t.rate < 0.0 { -1 } else { 1 };
                (0..stride(t.rate)).find_map(|d| get(f - d * dir))
            } else {
                get(f)
            }
        };
        let due = !t.playing || last_present.elapsed().as_secs_f64() >= 0.75 * fps.den as f64 / fps.num.max(1) as f64;
        let fresh = |p: &(i64, Arc<crate::Frame>, bool)| match shown {
            None => true,
            Some((sf, sfull)) => p.0 != sf || (p.2 && !sfull),
        };
        let mut changed = t.gen != last_gen;
        if changed {
            present_fails = 0;
        }
        last_gen = t.gen;
        match pick {
            Some(p) if due && fresh(&p) => {
                if i.stop.load(Ordering::Acquire) {
                    break;
                }
                let sink = i.sink.read().unwrap().clone();
                if sink.present(&p.1, fps.time_of(p.0), p.2) {
                    shown = Some((p.0, p.2));
                    i.presented.fetch_add(1, Ordering::Relaxed);
                    last_present = Instant::now();
                    present_fails = 0;
                    changed = true;
                } else if !t.playing {
                    present_fails = present_fails.saturating_add(1);
                }
            }
            _ if t.playing && due && shown.is_none_or(|s| s.0 != f) && last_missed != f => {
                last_missed = f;
                i.dropped.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
        if i.stop.load(Ordering::Acquire) {
            break;
        }
        if changed || last_status.elapsed() >= Duration::from_millis(250) {
            if let Some(cb) = i.listener.read().unwrap().as_ref() {
                cb(&status(i));
            }
            last_status = Instant::now();
        }
        let wait = if t.playing {
            present_fails = 0;
            Duration::from_millis(4)
        } else {
            let ms = match present_fails {
                0 | 1 => 30,
                2 => 60,
                3 => 120,
                _ => 250,
            };
            Duration::from_millis(ms)
        };
        let g = i.shared.t.lock().unwrap();
        if !i.stop.load(Ordering::Acquire) && !i.reshow.load(Ordering::Acquire) && g.gen == t.gen {
            let _ = i.shared.wake.wait_timeout(g, wait);
        }
    }
}
