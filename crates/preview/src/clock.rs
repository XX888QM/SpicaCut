
use crate::{samples_to_us, us_to_samples, AudioSource, Us, RATE};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) const CHUNK: usize = 256;
const BLOCK: usize = 2048;
const OVERLAP: usize = 256;
const BLIP: f64 = 0.06;

#[derive(Clone, Debug)]
pub(crate) struct Transport {
    pub playing: bool,
    pub scrubbing: bool,
    pub rate: f64,
    pub pos: Us,
    pub gen: u64,
    pub looping: Option<(Us, Us)>,
    pub duration: Us,
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    gen: u64,
    at: Instant,
    pos: f64,
    end: f64,
    speed: f64,
}

pub(crate) struct Shared {
    pub t: Mutex<Transport>,
    pub wake: Condvar,
    pub gen: AtomicU64,
    pub playing: AtomicBool,
    pub device_rate: AtomicU32,
    pub ended_gen: AtomicU64,
    pub keep_pitch: AtomicBool,
    pub scrub_audio: AtomicBool,
    anchors: Mutex<([Option<Anchor>; 8], usize)>,
}

impl Shared {
    pub fn new(duration: Us) -> Self {
        Shared {
            t: Mutex::new(Transport { playing: false, scrubbing: false, rate: 1.0, pos: 0, gen: 1, looping: None, duration }),
            wake: Condvar::new(),
            gen: AtomicU64::new(1),
            playing: AtomicBool::new(false),
            device_rate: AtomicU32::new(RATE),
            ended_gen: AtomicU64::new(0),
            keep_pitch: AtomicBool::new(true),
            scrub_audio: AtomicBool::new(true),
            anchors: Mutex::new(([None; 8], 0)),
        }
    }

    pub fn change(&self, f: impl FnOnce(&mut Transport)) {
        let mut t = self.t.lock().unwrap();
        t.pos = self.audible_locked(&t, Instant::now());
        f(&mut t);
        t.rate = if t.rate < 0.0 { t.rate.clamp(-2.0, -0.5) } else { t.rate.clamp(0.25, 4.0) };
        t.pos = t.pos.clamp(0, t.duration.max(0));
        if let Some((a, b)) = t.looping.filter(|_| t.playing) {
            if t.rate > 0.0 && (t.pos < a || t.pos >= b) {
                t.pos = a;
            } else if t.rate < 0.0 && (t.pos <= a || t.pos > b) {
                t.pos = b;
            }
        }
        t.gen += 1;
        self.gen.store(t.gen, Ordering::Release);
        self.playing.store(t.playing, Ordering::Release);
        drop(t);
        self.wake.notify_all();
    }

    pub fn now(&self) -> Us {
        let t = self.t.lock().unwrap();
        self.audible_locked(&t, Instant::now())
    }

    pub fn audible_locked(&self, t: &Transport, now: Instant) -> Us {
        if !t.playing {
            return t.pos;
        }
        let a = self.anchors.lock().unwrap();
        let best = a.0.iter().flatten().filter(|a| a.gen == t.gen && a.at <= now).max_by_key(|a| a.at);
        match best {
            Some(a) => {
                let p = a.pos + now.duration_since(a.at).as_secs_f64() * a.speed;
                samples_to_us(if a.speed >= 0.0 { p.min(a.end) } else { p.max(a.end) })
            }
            None => t.pos,
        }
    }
}

pub(crate) struct Chunk {
    gen: u64,
    start: f64,
    step: f64,
    len: usize,
    blip: bool,
    data: [f32; CHUNK * 2],
}

pub(crate) struct Consumer {
    rx: rtrb::Consumer<Chunk>,
    cur: Option<Chunk>,
    idx: usize,
}

impl Consumer {
    pub fn fill(&mut self, shared: &Shared, out: &mut [f32], channels: usize, device_rate: f64, play_at: Instant) {
        out.fill(0.0);
        let channels = channels.max(1);
        let gen = shared.gen.load(Ordering::Acquire);
        let playing = shared.playing.load(Ordering::Acquire);
        let ok = |c: &Chunk| if playing { c.gen == gen && !c.blip } else { c.blip };
        let frames = out.len() / channels;
        let mut new = [None; 4];
        let mut nn = 0;
        let mut i = 0;
        while i < frames {
            if self.cur.as_ref().is_some_and(|c| !ok(c) || self.idx >= c.len) {
                self.cur = None;
            }
            while self.cur.is_none() {
                match self.rx.pop() {
                    Ok(c) if ok(&c) => {
                        self.cur = Some(c);
                        self.idx = 0;
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            let Some(c) = &self.cur else { break };
            let n = (c.len - self.idx).min(frames - i);
            for k in 0..n {
                let (l, r) = (c.data[2 * (self.idx + k)], c.data[2 * (self.idx + k) + 1]);
                let o = &mut out[(i + k) * channels..(i + k + 1) * channels];
                if channels == 1 {
                    o[0] = 0.5 * (l + r);
                } else {
                    o[0] = l;
                    o[1] = r;
                }
            }
            if !c.blip && nn < new.len() {
                let pos = c.start + self.idx as f64 * c.step;
                let at = play_at + Duration::from_secs_f64(i as f64 / device_rate);
                new[nn] = Some(Anchor { gen, at, pos, end: pos + n as f64 * c.step, speed: c.step * device_rate });
                nn += 1;
            }
            self.idx += n;
            i += n;
        }
        if nn > 0 {
            if let Ok(mut a) = shared.anchors.try_lock() {
                for x in new.into_iter().flatten() {
                    let k = a.1;
                    a.0[k] = Some(x);
                    a.1 = (k + 1) % a.0.len();
                }
            }
        }
    }
}

#[derive(Default)]
struct Pending {
    data: Vec<f32>,
    at: usize,
    start: f64,
    step: f64,
}

impl Pending {
    fn left(&self) -> usize {
        (self.data.len() / 2).saturating_sub(self.at)
    }
    fn clear(&mut self) {
        self.data.clear();
        self.at = 0;
    }
    fn send(&mut self, tx: &mut rtrb::Producer<Chunk>, gen: u64, blip: bool) -> bool {
        let n = self.left().min(CHUNK);
        let mut c = Chunk { gen, start: self.start + self.at as f64 * self.step, step: self.step, len: n, blip, data: [0.0; CHUNK * 2] };
        c.data[..n * 2].copy_from_slice(&self.data[self.at * 2..(self.at + n) * 2]);
        if tx.push(c).is_err() {
            return false;
        }
        self.at += n;
        true
    }
}

pub(crate) struct Feeder {
    tx: rtrb::Producer<Chunk>,
    pub source: Box<dyn AudioSource>,
    gen: u64,
    cursor: f64,
    ended: bool,
    inbuf: Vec<f32>,
    pend: Pending,
    tail: Vec<f32>,
    blip: Pending,
    blip_pos: Option<Us>,
    blip_next: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fed {
    Idle,
    Full,
    Pushed,
    Ended,
}

pub(crate) fn pipe(chunks: usize, source: Box<dyn AudioSource>) -> (Feeder, Consumer) {
    let (tx, rx) = rtrb::RingBuffer::new(chunks.max(2));
    let f = Feeder {
        tx,
        source,
        gen: 0,
        cursor: 0.0,
        ended: false,
        inbuf: Vec::new(),
        pend: Pending::default(),
        tail: Vec::new(),
        blip: Pending::default(),
        blip_pos: None,
        blip_next: Instant::now(),
    };
    (f, Consumer { rx, cur: None, idx: 0 })
}

fn lerp(x: &[f32], pos: f64) -> (f32, f32) {
    let j = pos.max(0.0).floor() as usize;
    let f = (pos - j as f64) as f32;
    let get = |k: usize, ch: usize| x.get(2 * k + ch).copied().unwrap_or(0.0);
    let a = (get(j, 0), get(j, 1));
    let b = (get(j + 1, 0), get(j + 1, 1));
    (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
}

impl Feeder {
    pub fn set_source(&mut self, s: Box<dyn AudioSource>) {
        self.source = s;
        self.gen = 0;
    }

    fn linear(&mut self, from: f64, step: f64, n: usize, out: &mut Vec<f32>) {
        let i0 = from.floor() as i64;
        let need = ((from + n as f64 * step).floor() as i64 - i0 + 2).max(2) as usize;
        self.inbuf.resize(need * 2, 0.0);
        self.source.render(i0, &mut self.inbuf);
        out.clear();
        for k in 0..n {
            let (l, r) = lerp(&self.inbuf, from + k as f64 * step - i0 as f64);
            out.extend_from_slice(&[l, r]);
        }
    }

    fn stretched(&mut self, n: usize, speed: f64, dev: f64) -> Vec<f32> {
        let r = RATE as f64 / dev;
        let pad = (0.05 * dev).ceil();
        let m = n + OVERLAP;
        let in_frames = (m as f64 * speed + 2.0 * pad).ceil() as usize + 2;
        let mut dev_in = Vec::new();
        self.linear(self.cursor - pad * r, r, in_frames, &mut dev_in);
        let y = yunxin_audio::stretch::stretch_map(&dev_in, 2, dev as u32, m, |t| pad + t * speed, &yunxin_core::Reporter::silent()).unwrap_or_else(|_| vec![0.0; m * 2]);
        let mut out = y[..n * 2].to_vec();
        if self.tail.len() == OVERLAP * 2 {
            for i in 0..OVERLAP.min(n) {
                let w = (i as f32 + 0.5) / OVERLAP as f32;
                for ch in 0..2 {
                    out[2 * i + ch] = self.tail[2 * i + ch] * (1.0 - w) + out[2 * i + ch] * w;
                }
            }
        }
        self.tail = y[n * 2..].to_vec();
        out
    }

    fn fill(&mut self, t: &Transport, shared: &Shared) -> bool {
        let dev = shared.device_rate.load(Ordering::Relaxed).max(1) as f64;
        let fwd = t.rate > 0.0;
        let step = t.rate * RATE as f64 / dev;
        let lp = t.looping.filter(|(a, b)| b > a).map(|(a, b)| (us_to_samples(a), us_to_samples(b)));
        let (lo, hi) = lp.unwrap_or((0.0, us_to_samples(t.duration)));
        let at_end = if fwd { self.cursor >= hi - 1e-6 } else { self.cursor <= lo + 1e-6 };
        if at_end {
            if lp.is_none() {
                self.ended = true;
                shared.ended_gen.store(t.gen, Ordering::Release);
                shared.wake.notify_all();
                return false;
            }
            self.cursor = if fwd { lo } else { hi };
            self.tail.clear();
        }
        let room = if fwd { hi - self.cursor } else { self.cursor - lo };
        let n_max = ((room / step.abs()).ceil() as usize).max(1);
        let pitch = fwd && (t.rate - 1.0).abs() > 1e-6 && shared.keep_pitch.load(Ordering::Relaxed);
        let data = if !fwd {
            self.tail.clear();
            vec![0.0; n_max.min(CHUNK) * 2]
        } else if pitch {
            self.stretched(n_max.min(BLOCK), t.rate, dev)
        } else {
            self.tail.clear();
            let mut v = Vec::new();
            self.linear(self.cursor, step, n_max.min(CHUNK), &mut v);
            v
        };
        let n = data.len() / 2;
        self.pend = Pending { data, at: 0, start: self.cursor, step };
        self.cursor += n as f64 * step;
        true
    }

    fn scrub_blip(&mut self, t: &Transport, shared: &Shared) -> Fed {
        let now = Instant::now();
        if self.blip.left() == 0 && t.scrubbing && shared.scrub_audio.load(Ordering::Relaxed) && self.blip_pos != Some(t.pos) && now >= self.blip_next {
            let dev = shared.device_rate.load(Ordering::Relaxed).max(1) as f64;
            let n = (BLIP * dev) as usize;
            let mut v = Vec::new();
            self.linear(us_to_samples(t.pos), RATE as f64 / dev, n, &mut v);
            let fade = (0.004 * dev) as usize;
            for i in 0..fade.min(n / 2) {
                let w = i as f32 / fade as f32;
                for ch in 0..2 {
                    v[2 * i + ch] *= w;
                    v[2 * (n - 1 - i) + ch] *= w;
                }
            }
            self.blip = Pending { data: v, at: 0, start: 0.0, step: 0.0 };
            self.blip_pos = Some(t.pos);
            self.blip_next = now + Duration::from_secs_f64(BLIP);
        }
        if self.blip.left() == 0 {
            return Fed::Idle;
        }
        if self.blip.send(&mut self.tx, t.gen, true) {
            Fed::Pushed
        } else {
            Fed::Full
        }
    }

    pub fn step(&mut self, shared: &Shared) -> Fed {
        let t = shared.t.lock().unwrap().clone();
        if t.gen != self.gen {
            self.gen = t.gen;
            self.cursor = us_to_samples(t.pos);
            self.ended = false;
            self.pend.clear();
            self.tail.clear();
        }
        if !t.playing {
            return self.scrub_blip(&t, shared);
        }
        self.blip.clear();
        self.blip_pos = None;
        if self.ended {
            return Fed::Idle;
        }
        if self.tx.slots() == 0 {
            return Fed::Full;
        }
        if self.pend.left() == 0 && !self.fill(&t, shared) {
            return Fed::Ended;
        }
        if shared.gen.load(Ordering::Acquire) != t.gen {
            return Fed::Idle;
        }
        if self.pend.send(&mut self.tx, t.gen, false) {
            Fed::Pushed
        } else {
            Fed::Full
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SECOND;

    fn ramp() -> Box<dyn AudioSource> {
        Box::new(|s: i64, out: &mut [f32]| {
            for (k, f) in out.chunks_mut(2).enumerate() {
                let v = (s + k as i64) as f32 / 1e6;
                f[0] = v;
                f[1] = v;
            }
        })
    }

    fn sine(hz: f64) -> Box<dyn AudioSource> {
        Box::new(move |s: i64, out: &mut [f32]| {
            for (k, f) in out.chunks_mut(2).enumerate() {
                let v = (((s + k as i64) as f64 / RATE as f64) * hz * std::f64::consts::TAU).sin() as f32 * 0.5;
                f[0] = v;
                f[1] = v;
            }
        })
    }

    fn setup() -> (Shared, Feeder, Consumer) {
        let sh = Shared::new(10 * SECOND);
        sh.keep_pitch.store(false, Ordering::Relaxed);
        let (f, c) = pipe(8, ramp());
        (sh, f, c)
    }

    fn feed(f: &mut Feeder, sh: &Shared) {
        while f.step(sh) == Fed::Pushed {}
    }

    #[test]
    fn plays_from_seek_point_and_clock_follows_audio() {
        let (sh, mut f, mut c) = setup();
        sh.change(|t| {
            t.pos = SECOND;
            t.playing = true;
        });
        feed(&mut f, &sh);
        let t0 = Instant::now();
        let mut out = vec![0.0; 480 * 2];
        c.fill(&sh, &mut out, 2, 48_000.0, t0);
        assert!((out[0] * 1e6 - 48_000.0).abs() < 1.0, "{}", out[0] * 1e6);
        assert!((out[2 * 479] * 1e6 - 48_479.0).abs() < 1.0);
        let t = sh.t.lock().unwrap().clone();
        let p = sh.audible_locked(&t, t0 + Duration::from_millis(5));
        assert!((p - 1_005_000).abs() < 50, "{p}");
        let p = sh.audible_locked(&t, t0 + Duration::from_millis(50));
        assert!((p - 1_010_000).abs() < 50, "{p}");
    }

    #[test]
    fn double_speed_and_device_rate() {
        let (sh, mut f, mut c) = setup();
        sh.device_rate.store(44_100, Ordering::Relaxed);
        sh.change(|t| {
            t.rate = 2.0;
            t.playing = true;
        });
        feed(&mut f, &sh);
        let t0 = Instant::now();
        let mut out = vec![0.0; 441 * 2];
        c.fill(&sh, &mut out, 2, 44_100.0, t0);
        assert!((out[2 * 440] * 1e6 - 440.0 * 2.0 * 48_000.0 / 44_100.0).abs() < 1.0);
        let t = sh.t.lock().unwrap().clone();
        let p = sh.audible_locked(&t, t0 + Duration::from_millis(10));
        assert!((p - 20_000).abs() < 50, "{p}");
    }

    #[test]
    fn seek_drops_stale_audio_and_pause_freezes() {
        let (sh, mut f, mut c) = setup();
        sh.change(|t| t.playing = true);
        feed(&mut f, &sh);
        sh.change(|t| t.pos = 3 * SECOND);
        let mut out = vec![1.0; 64 * 2];
        c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
        assert!(out.iter().all(|&v| v == 0.0));
        assert_eq!(sh.now(), 3 * SECOND);
        feed(&mut f, &sh);
        c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
        assert!((out[0] * 1e6 - 144_000.0).abs() < 1.0);
        sh.change(|t| t.playing = false);
        let p = sh.now();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(sh.now(), p);
    }

    #[test]
    fn loop_wraps_exactly_and_end_stops() {
        let (sh, mut f, mut c) = setup();
        sh.change(|t| {
            t.looping = Some((100_000, 110_000));
            t.playing = true;
        });
        feed(&mut f, &sh);
        let mut out = vec![0.0; 1000 * 2];
        c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
        let v: Vec<i64> = out.chunks(2).map(|x| (x[0] * 1e6).round() as i64).collect();
        assert_eq!(v[0], 4800);
        assert_eq!(v[479], 5279);
        assert_eq!(v[480], 4800);
        sh.change(|t| {
            t.looping = None;
            t.pos = t.duration - 1000;
        });
        c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
        let mut n = 0;
        loop {
            match f.step(&sh) {
                Fed::Pushed => n += 1,
                Fed::Ended => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(n, 1);
        assert_eq!(sh.ended_gen.load(Ordering::Relaxed), sh.t.lock().unwrap().gen);
    }

    #[test]
    fn reverse_is_silent_and_clock_runs_backwards_to_zero() {
        let (sh, mut f, mut c) = setup();
        sh.change(|t| {
            t.pos = 100_000;
            t.rate = -1.0;
            t.playing = true;
        });
        assert_eq!(sh.t.lock().unwrap().rate, -1.0);
        feed(&mut f, &sh);
        let t0 = Instant::now();
        let mut out = vec![1.0; 480 * 2];
        c.fill(&sh, &mut out, 2, 48_000.0, t0);
        assert!(out.iter().all(|&v| v == 0.0), "倒放静音");
        let t = sh.t.lock().unwrap().clone();
        let p = sh.audible_locked(&t, t0 + Duration::from_millis(5));
        assert!((p - 95_000).abs() < 50, "倒着走：{p}");
        let p = sh.audible_locked(&t, t0 + Duration::from_millis(50));
        assert!((p - 90_000).abs() < 50, "停在这块声音末尾：{p}");
        loop {
            c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
            match f.step(&sh) {
                Fed::Ended => break,
                Fed::Pushed | Fed::Full => {}
                Fed::Idle => panic!("不该闲着"),
            }
        }
        sh.change(|t| t.rate = -9.0);
        assert_eq!(sh.t.lock().unwrap().rate, -2.0);
        sh.change(|t| t.rate = -0.1);
        assert_eq!(sh.t.lock().unwrap().rate, -0.5);
    }

    #[test]
    fn reverse_loop_wraps_to_region_end() {
        let (sh, mut f, mut c) = setup();
        sh.change(|t| {
            t.looping = Some((100_000, 110_000));
            t.rate = -1.0;
            t.playing = true;
        });
        assert_eq!(sh.t.lock().unwrap().pos, 110_000, "倒放循环从区间尾开始");
        feed(&mut f, &sh);
        let mut out = vec![0.0; 1000 * 2];
        let t0 = Instant::now();
        c.fill(&sh, &mut out, 2, 48_000.0, t0);
        let t = sh.t.lock().unwrap().clone();
        let p = sh.audible_locked(&t, t0 + Duration::from_micros(12_500));
        assert!((p - 107_500).abs() < 100, "{p}");
    }

    fn freq(x: &[f32]) -> f64 {
        let l: Vec<f32> = x.chunks(2).map(|c| c[0]).collect();
        let z = l.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        z as f64 * RATE as f64 / l.len() as f64
    }

    fn play_out(rate: f64, keep_pitch: bool, src: Box<dyn AudioSource>) -> (Vec<f32>, Us) {
        let sh = Shared::new(10 * SECOND);
        sh.keep_pitch.store(keep_pitch, Ordering::Relaxed);
        let (mut f, mut c) = pipe(8, src);
        sh.change(|t| {
            t.rate = rate;
            t.playing = true;
        });
        let mut all = Vec::new();
        let t0 = Instant::now();
        let mut buf = vec![0.0; 240 * 2];
        for k in 0..200 {
            feed(&mut f, &sh);
            c.fill(&sh, &mut buf, 2, 48_000.0, t0 + Duration::from_millis(5 * k));
            all.extend_from_slice(&buf);
        }
        let t = sh.t.lock().unwrap().clone();
        (all, sh.audible_locked(&t, t0 + Duration::from_millis(1000)))
    }

    #[test]
    fn keep_pitch_at_half_and_double_speed() {
        for rate in [0.25, 0.5, 0.75, 2.0, 3.0, 4.0] {
            let (out, pos) = play_out(rate, true, sine(440.0));
            let f = freq(&out[4800..]);
            assert!((f - 440.0).abs() < 15.0, "{rate}× 保音调，频率 {f}");
            assert!((pos - (rate * SECOND as f64) as Us).abs() < 15_000, "{rate}× 时钟 {pos}");
            let l: Vec<f32> = out.chunks(2).map(|c| c[0]).collect();
            let jump = l.windows(2).skip(4800).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.12, "{rate}× 有咔哒声：{jump}");
        }
        let (out, _) = play_out(2.0, false, sine(440.0));
        let f = freq(&out[4800..]);
        assert!((f - 880.0).abs() < 20.0, "磁带式 {f}");
    }

    #[test]
    fn scrub_blips_while_paused_without_moving_clock() {
        let (sh, mut f, mut c) = setup();
        sh.change(|t| {
            t.pos = 2 * SECOND;
            t.scrubbing = true;
        });
        let mut heard = Vec::new();
        let mut out = vec![0.0; 256 * 2];
        for _ in 0..16 {
            feed(&mut f, &sh);
            c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
            heard.extend(out.chunks(2).map(|x| x[0]));
        }
        let n = heard.iter().filter(|v| **v != 0.0).count();
        assert!((2700..=2880).contains(&n), "放了 60 ms 左右：{n}");
        assert!((heard[1440] * 1e6 - (96_000.0 + 1440.0)).abs() < 2.0, "{}", heard[1440] * 1e6);
        assert_eq!(sh.now(), 2 * SECOND, "不动时钟");
        feed(&mut f, &sh);
        c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
        assert!(out.iter().all(|v| *v == 0.0));
        sh.scrub_audio.store(false, Ordering::Relaxed);
        sh.change(|t| t.pos = 3 * SECOND);
        std::thread::sleep(Duration::from_millis(70));
        feed(&mut f, &sh);
        c.fill(&sh, &mut out, 2, 48_000.0, Instant::now());
        assert!(out.iter().all(|v| *v == 0.0));
    }
}
