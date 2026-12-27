
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use yunxin_core::{Clip, Color, FaceMask, Fps, Id, Layer, MaskRegion, Op, Project, Reporter, Source, Speed, Track, TrackKind, Transition, Us, SECOND};
use yunxin_engine::out::{export_gif_checked, export_project_checked, FaceCheck, StillGate};
use yunxin_engine::Config;
use yunxin_vision::face::{FaceBox, FaceDetector};

const NEST_DEPTH: usize = 16;


struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo { lo } else { lo + self.below((hi - lo + 1) as u64) as i64 }
    }
    fn pct(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
    fn pick<T: Clone>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize].clone()
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn when(&mut self, lo: Us, hi: Us) -> Us {
        let t = match self.below(4) {
            0 => Fps::new(30, 1).time_of(self.int(lo / 33_333, hi / 33_333 + 1)),
            1 => self.int(lo / 100_000, hi / 100_000 + 1) * 100_000,
            _ => self.int(lo, hi),
        };
        (t + self.pick(&[0, 0, 0, 1, -1])).clamp(lo, hi.max(lo))
    }
}

struct Gen<'r> {
    rng: &'r mut Rng,
    next: u32,
}

impl Gen<'_> {
    fn id(&mut self) -> Id {
        self.next += 1;
        Id::from(format!("k{}", self.next).as_str())
    }

    fn mask(&mut self, from: Us, cover_to: Us) -> FaceMask {
        let fps = self.rng.pick(&[10.0, 20.0, 25.0, 30.0]);
        let need = (((cover_to - from).max(0)) as f64 * fps / 1e6).ceil() as i64;
        let n = (need + self.rng.int(-3, 2)).clamp(0, 400) as usize;
        let frames = (0..n).map(|_| if self.rng.pct(50) { vec![MaskRegion { x: 0.3, y: 0.3, w: 0.2, h: 0.2, oval: true }] } else { vec![] }).collect();
        FaceMask { from, fps, cell: 0.05, frames, ok: true, leaks: vec![], faces: self.rng.pct(85), picks: vec![] }
    }

    fn speed(&mut self) -> Speed {
        if self.rng.pct(8) {
            let s = [0.5, 1.0, 2.0, 3.0];
            Speed::Curve(vec![[0.0, self.rng.pick(&s)], [0.5, self.rng.pick(&s)], [1.0, self.rng.pick(&s)]])
        } else if self.rng.pct(65) {
            Speed::Constant(1.0)
        } else {
            Speed::Constant(self.rng.pick(&[0.5, 2.0, 1.5, 0.75, 3.0, 0.25]))
        }
    }

    fn clip(&mut self, depth: usize, max_depth: usize) -> Clip {
        let id = self.id();
        let still = |src: Source, len: Us| Clip::new(id.clone(), src, 0, 0, len);
        match self.rng.below(13) {
            0..=5 => {
                let d = self.rng.int(200_000, 2_500_000);
                let src_in = if self.rng.pct(30) { 0 } else { self.rng.when(0, d / 2) };
                let src_out = if self.rng.pct(30) { d } else { self.rng.when((src_in + 50_000).min(d), d) }.max(src_in + 1);
                let duration = if self.rng.pct(85) { Some(d) } else { None };
                let mut c = Clip::new(id.clone(), Source::Video { path: "v.mp4".into(), duration }, 0, src_in, src_out);
                c.speed = self.speed();
                c.reverse = self.rng.pct(30);
                if self.rng.pct(45) {
                    let from = if self.rng.pct(50) { src_in } else { self.rng.when((src_in - 150_000).max(0), src_in + 80_000) };
                    let to = src_out + self.rng.int(-60_000, 150_000);
                    c.face_mask = Some(self.mask(from, to));
                }
                c
            }
            6 => {
                let at = self.rng.when(0, 2_000_000);
                let len = self.rng.int(60_000, 1_200_000);
                let mut c = still(Source::Freeze { path: "v.mp4".into(), at }, len);
                if self.rng.pct(50) {
                    c.face_mask = Some(self.mask(at, at + 1));
                }
                c
            }
            7 | 8 => {
                let len = self.rng.int(60_000, 1_200_000);
                let mut c = still(Source::Solid { color: Color([128, 128, 128, 255]) }, len);
                if self.rng.pct(35) {
                    c.face_mask = Some(self.mask(0, len));
                }
                c
            }
            9 => {
                let len = self.rng.int(60_000, 800_000);
                let mut c = still(Source::Sticker { name: "s".into() }, len);
                if self.rng.pct(40) {
                    c.face_mask = Some(self.mask(0, len));
                }
                c
            }
            10 | 11 if depth < max_depth => {
                let nt = self.rng.int(1, 2) as usize;
                let inner = self.tracks(depth + 1, max_depth, nt, 2);
                let end = yunxin_core::query::tracks_end(&inner);
                if end <= 60_000 {
                    return still(Source::Solid { color: Color([0, 0, 0, 255]) }, 300_000);
                }
                let src_in = if self.rng.pct(40) { 0 } else { self.rng.when(0, end / 2) };
                let src_out = if self.rng.pct(40) { end } else { self.rng.when(src_in + 30_000, end) }.max(src_in + 1);
                let mut c = Clip::new(id.clone(), Source::Compound { tracks: inner }, 0, src_in, src_out);
                c.speed = self.speed();
                c.reverse = self.rng.pct(30);
                if self.rng.pct(5) {
                    c.face_mask = Some(self.mask(0, src_out));
                }
                c
            }
            _ => still(Source::Image { path: "p.png".into() }, self.rng.int(60_000, 900_000)),
        }
    }

    fn tracks(&mut self, depth: usize, max_depth: usize, nt: usize, max_clips: i64) -> Vec<Track> {
        (0..nt)
            .map(|_| {
                let mut t = Track::new(self.id(), TrackKind::Video);
                t.hidden = self.rng.pct(8);
                let mut at = if self.rng.pct(50) { 0 } else { self.rng.when(0, 300_000) };
                for ci in 0..self.rng.int(1, max_clips) as usize {
                    let mut c = self.clip(depth, max_depth);
                    if ci > 0 && self.rng.pct(30) {
                        at += self.rng.int(1, 250_000);
                    }
                    c.start = at;
                    c.disabled = self.rng.pct(7);
                    if let Some(prev) = t.clips.last().filter(|p| p.end() == c.start) {
                        let max = prev.len().min(c.len());
                        if max > 0 && self.rng.pct(40) {
                            c.transition = Some(Transition { kind: "dissolve".into(), duration: self.rng.int(1, max) });
                        }
                    }
                    at = c.end();
                    t.clips.push(c);
                }
                t
            })
            .collect()
    }

    fn deep(&mut self, levels: usize) -> Clip {
        let mut c = loop {
            let c = self.clip(0, 0);
            if matches!(c.source, Source::Video { .. }) {
                break c;
            }
        };
        let (a, b) = (c.src_in, c.src_out);
        let mut m = self.mask(a, b);
        m.faces = true;
        c.face_mask = Some(m);
        for _ in 0..levels {
            c.start = if self.rng.pct(50) { 0 } else { self.rng.int(0, 100_000) };
            let inner = vec![Track { clips: vec![c], ..Track::new(self.id(), TrackKind::Video) }];
            let end = yunxin_core::query::tracks_end(&inner);
            let src_in = if self.rng.pct(60) { 0 } else { self.rng.int(0, end / 4) };
            let src_out = if self.rng.pct(60) { end } else { self.rng.int(src_in + 1 + (end - src_in) / 2, end) };
            let mut o = Clip::new(self.id(), Source::Compound { tracks: inner }, 0, src_in, src_out);
            o.reverse = self.rng.pct(25);
            if self.rng.pct(20) {
                o.speed = Speed::Constant(self.rng.pick(&[0.5, 2.0]));
            }
            c = o;
        }
        c
    }
}

fn project(rng: &mut Rng) -> Project {
    let mut p = Project::new(320, 240, Fps::new(30, 1));
    let mut g = Gen { rng, next: 0 };
    p.tracks = if g.rng.pct(15) {
        let levels = g.rng.int(12, 19) as usize;
        let mut t = Track::new(g.id(), TrackKind::Video);
        t.clips.push(g.deep(levels));
        let mut ts = vec![t];
        if g.rng.pct(50) {
            ts.extend(g.tracks(0, 1, 1, 2));
        }
        ts
    } else {
        let (max_depth, nt) = (g.rng.int(0, 3) as usize, g.rng.int(1, 3) as usize);
        g.tracks(0, max_depth, nt, 3)
    };
    p
}

fn find<'a>(ls: &'a [Layer], id: &Id) -> Option<&'a Layer> {
    ls.iter().find_map(|l| if &l.clip == id { Some(l) } else { find(&l.children, id) })
}

fn spec_leaves(tracks: &[Track], depth: usize, out: &mut Vec<Id>) {
    for c in tracks.iter().flat_map(|t| &t.clips) {
        if c.face_mask.as_ref().is_some_and(|m| m.faces) {
            out.push(c.id.clone());
        } else if let Source::Compound { tracks } = &c.source {
            if depth >= NEST_DEPTH {
                out.push(c.id.clone());
            } else {
                spec_leaves(tracks, depth + 1, out);
            }
        }
    }
}

fn masked_on_screen(p: &Project, leaves: &[Id], t: Us) -> bool {
    let ls = yunxin_core::layers_at(p, t);
    leaves.iter().any(|id| find(&ls, id).is_some())
}

fn show(p: &Project) -> String {
    let s = serde_json::to_string(&p.tracks).unwrap_or_default();
    if s.chars().count() > 2000 { format!("{}…（共 {} 字）", s.chars().take(2000).collect::<String>(), s.len()) } else { s }
}

fn cfg() -> Config {
    Config { speech_dir: None, face_model: None, ..Config::from_env() }
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-engine-mask-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn name(rng: &mut Rng, ext: &str) -> String {
    let parts = ["成片", "a", " ", ".", "😀", "é", "\u{200b}", "#", "-", "x.y", "导出"];
    let mut s: String = (0..rng.int(1, 5)).map(|_| rng.pick(&parts)).collect();
    if s.trim_matches('.').is_empty() {
        s = "成片".into();
    }
    format!("{s}.{ext}")
}

fn dir_is_empty(d: &Path) -> Vec<String> {
    std::fs::read_dir(d).map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

const FPS: [Fps; 7] = [Fps::new(10, 1), Fps::new(24, 1), Fps::new(25, 1), Fps::new(30, 1), Fps::new(30000, 1001), Fps::new(60, 1), Fps::new(120, 1)];


#[test]
fn still_outlets_pass_unchecked_only_when_no_masked_clip_is_on_screen() {
    let cfg = cfg();
    let dir = scratch("still");
    let r = Reporter::silent();
    let (mut free, mut gated) = (0, 0);
    for case in 0..3000u64 {
        let seed = 0xB186_0000 + case;
        let mut rng = Rng::new(seed);
        let p = project(&mut rng);
        let total = yunxin_core::duration(&p);
        if total <= 0 {
            continue;
        }
        let mut leaves = Vec::new();
        spec_leaves(&p.tracks, 0, &mut leaves);
        let mut gate = StillGate::new(&p, &dir, &[], FaceCheck::With(&cfg, None));
        for _ in 0..4 {
            let at = rng.when(0, total);
            let on = masked_on_screen(&p, &leaves, at);
            let got = gate.check(at, &[0; 16], (2, 2), (2, 2), &r);
            assert_eq!(got.is_ok(), !on, "种子 {seed:#x} 时刻 {at}：画面上有打码片段 = {on}，回 {:?}；草稿 {}", got.as_ref().err().map(|e| &e.message), show(&p));
            match got {
                Ok(()) => free += 1,
                Err(e) => {
                    assert!(e.message.contains("打码") || e.message.contains("找脸"), "{}", e.message);
                    gated += 1;
                }
            }
        }
    }
    assert!(free > 1000 && gated > 1000, "两种都要碰到不少：直接放 {free}、拦下 {gated}");
    assert!(dir_is_empty(&dir).is_empty(), "出图关不该写文件");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn video_and_gif_leave_no_file_when_a_masked_clip_cannot_be_checked() {
    let cfg = cfg();
    let dir = scratch("refuse");
    let r = Reporter::silent();
    let (mut videos, mut gifs) = (0, 0);
    for case in 0..1500u64 {
        let seed = 0xB095_0000 + case;
        let mut rng = Rng::new(seed);
        let p = project(&mut rng);
        let total = yunxin_core::duration(&p);
        if total <= 0 {
            continue;
        }
        let mut leaves = Vec::new();
        spec_leaves(&p.tracks, 0, &mut leaves);
        let fps = rng.pick(&FPS);
        let start = if rng.pct(40) { 0 } else { rng.when(0, total - 1) };
        let end = rng.int(start + 1, total + 200_000);
        let dur = end.min(total) - start;
        let (fnum, fden) = (fps.num as i128, fps.den as i128);
        let frames = ((dur as i128 * fnum + fden * 500_000) / (fden * 1_000_000)).max(1) as i64;
        if (0..frames).any(|i| masked_on_screen(&p, &leaves, start + fps.time_of(i))) {
            let out = dir.join(name(&mut rng, "mp4"));
            let mut o = yunxin_export::ExportOptions::new(&out);
            (o.audio, o.fps, o.range) = (None, Some(fps), Some((start, end)));
            let e = export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg, None), &r).err().unwrap_or_else(|| panic!("种子 {seed:#x}：有打码却导出了"));
            assert!(e.message.contains("打码"), "种子 {seed:#x}：{}", e.message);
            assert!(dir_is_empty(&dir).is_empty(), "种子 {seed:#x}：没导成却留了文件 {:?}", dir_is_empty(&dir));
            videos += 1;
        }
        let gfps = rng.int(1, 30) as u32;
        let from = rng.when(0, total - 1);
        let to = rng.int(from + 1, total + 100_000);
        let n = (((to.min(total) - from) as f64 * gfps as f64 / 1e6).round() as i64).max(1);
        let rate = Fps::new(gfps, 1);
        if (0..n).any(|k| masked_on_screen(&p, &leaves, from + rate.time_of(k))) {
            let out = dir.join(name(&mut rng, "gif"));
            let o = yunxin_export::GifOptions { fps: Some(gfps), ..Default::default() };
            let e = export_gif_checked(&p, &dir, from, to, &out, &[], &o, FaceCheck::With(&cfg, None), &r).err().unwrap_or_else(|| panic!("种子 {seed:#x}：有打码却导了动图"));
            assert!(e.message.contains("打码"), "种子 {seed:#x}：{}", e.message);
            assert!(dir_is_empty(&dir).is_empty(), "种子 {seed:#x}：没导成却留了文件");
            gifs += 1;
        }
    }
    assert!(videos > 300 && gifs > 300, "碰到的太少：视频 {videos}、动图 {gifs}");
    let _ = std::fs::remove_dir_all(&dir);
}


fn numbered(from: Us, fps: f64, n: usize) -> FaceMask {
    FaceMask { from, fps, cell: 0.05, frames: (0..n).map(|k| vec![MaskRegion { x: k as f64, y: 0.0, w: 0.1, h: 0.1, oval: true }]).collect(), ok: true, leaks: vec![], faces: true, picks: vec![] }
}

fn index_at(f: &FaceMask, m: Us, d: Option<Us>) -> Option<usize> {
    f.at_for(m, d).first().map(|g| g.x as usize)
}

#[test]
fn mask_frame_lookup_is_monotone_contiguous_and_round_trips() {
    let mut rng = Rng::new(0xB150);
    let fpss = [10.0, 24.0, 25.0, 30000.0 / 1001.0, 30.0, 60.0, 120.0];
    let mut covered_cases = 0;
    for case in 0..4000 {
        let fps = rng.pick(&fpss);
        let from = rng.when(0, 3 * SECOND);
        let n = rng.int(0, 150) as usize;
        let span = (n as f64 * 1e6 / fps) as Us;
        let d = if rng.pct(30) { None } else { Some(rng.int((from - SECOND).max(1), from + span + SECOND)) };
        let f = numbered(from, fps, n);
        let mut ms: Vec<Us> = (0..200).map(|_| rng.int(from - 500_000, from + span + 500_000)).collect();
        ms.extend([from - 1, from, from + 1, from + span - 1, from + span, from + span + 1]);
        if let Some(d) = d {
            let fu = (1e6 / fps) as Us;
            ms.extend([d - fu - 1, d - fu, d - fu + 1, d - 1, d, d + 1]);
        }
        ms.sort_unstable();
        ms.dedup();
        let ctx = || format!("第 {case} 组：from {from} fps {fps} 帧数 {n} 总长 {d:?}");
        let mut last: Option<usize> = None;
        let mut state = 0;
        for &m in &ms {
            let k = index_at(&f, m, d);
            assert_eq!(f.covers_for(m, d), k.is_some(), "{} m {m}", ctx());
            if m < from {
                assert!(k.is_none(), "{} m {m}：早于计划起点", ctx());
            }
            if let Some(k) = k {
                assert!(last.is_none_or(|l| k >= l), "{} m {m}：帧号往回跳 {last:?} → {k}", ctx());
                last = Some(k);
                assert!(state < 2, "{} m {m}：盖住的时刻断成了两截", ctx());
                state = 1;
                assert_eq!(f.at_clamped_for(m, d), f.at_for(m, d), "{} m {m}", ctx());
            } else {
                if state == 1 {
                    state = 2;
                }
                let c = f.at_clamped_for(m, d).first().map(|g| g.x as usize);
                assert!(n == 0 && c.is_none() || c.is_some_and(|c| c == 0 || c == n - 1), "{} m {m}：兜底只取头尾，取了 {c:?}", ctx());
            }
        }
        if d.is_none() {
            for k in 0..n {
                let t = from + (k as f64 * 1e6 / fps).round() as Us;
                for m in [t - 1, t, t + 1].into_iter().filter(|&m| m >= from) {
                    assert_eq!(index_at(&f, m, None), Some(k), "{} 第 {k} 帧的开头 {m}", ctx());
                }
            }
        }
        covered_cases += usize::from(last.is_some());
    }
    assert!(covered_cases > 2000);
}

#[test]
fn reversed_untrimmed_tail_masks_the_real_last_frame() {
    let mut n_cases = 0u64;
    for fps in [24.0, 25.0, 30.0, 30000.0 / 1001.0, 50.0, 60.0, 120.0] {
        for total_frames in 1..=40i64 {
            let d = (total_frames as f64 * 1e6 / fps).round() as Us;
            for i in 0..total_frames {
                for phi in [0.0, 0.1, 0.25, 0.49, 0.51, 0.75, 0.99] {
                    let from = ((i as f64 + phi) * 1e6 / fps).round() as Us;
                    if from >= d {
                        continue;
                    }
                    let f_frames = from as f64 * fps / 1e6;
                    let left = (d - from) as f64 * fps / 1e6;
                    let mut counts = vec![left.round() as usize, (left - 1e-6).ceil() as usize];
                    counts.dedup();
                    for n in counts.into_iter().filter(|&n| n > 0) {
                        let f = numbered(from, fps, n);
                        let ctx = format!("fps {fps} 文件 {total_frames} 帧 from {from}（第 {i} 帧 + {phi}）计划 {n} 帧");
                        let want = (total_frames - 1 - (f_frames.round() as i64).min(total_frames - 1)) as usize;
                        assert_eq!(index_at(&f, d, Some(d)), Some(want), "{ctx}：倒放首帧没挡文件真正的尾帧");
                        let fu = 1e6 / fps;
                        let mut m = from;
                        while m <= d {
                            for x in [m, (m + (fu / 2.0) as Us).min(d), (m + fu as Us - 1).min(d)] {
                                assert!(f.covers_for(x, Some(d)), "{ctx}：{x} 没算扫过");
                            }
                            m += fu.ceil() as Us;
                        }
                        assert!(f.covers_for(d, Some(d)) && f.covers_for(d - 1, Some(d)));
                        n_cases += 1;
                    }
                }
            }
        }
    }
    assert!(n_cases > 20_000, "{n_cases}");
}


#[test]
fn freeze_and_replace_never_drop_the_need_to_hide_faces() {
    let cfg = cfg();
    let dir = scratch("freeze");
    let r = Reporter::silent();
    let (mut froze, mut replaced) = (0, 0);
    for case in 0..2500u64 {
        let seed = 0xB173_0000 + case;
        let mut rng = Rng::new(seed);
        let fps = rng.pick(&[10.0, 24.0, 25.0, 30000.0 / 1001.0, 30.0, 60.0]);
        let d = rng.int(300_000, 3_000_000);
        let src_in = if rng.pct(40) { 0 } else { rng.when(0, d / 2) };
        let src_out = if rng.pct(40) { d } else { rng.int(src_in + 100_000, d) }.min(d);
        if src_out - src_in < 100_000 {
            continue;
        }
        let mut c = Clip::new(Id::from("v"), Source::Video { path: "v.mp4".into(), duration: Some(d) }, 0, src_in, src_out);
        c.reverse = rng.pct(25);
        c.speed = Speed::Constant(rng.pick(&[1.0, 1.0, 0.5, 2.0]));
        let has_mask = rng.pct(85);
        if has_mask {
            let from = if rng.pct(50) { src_in } else { rng.when(0, src_in + 200_000) };
            let n = rng.int(0, ((src_out - from).max(0) as f64 * fps / 1e6).ceil() as i64 + 2) as usize;
            let frames: Vec<Vec<MaskRegion>> = (0..n)
                .map(|k| (0..rng.int(0, 2)).map(|j| MaskRegion { x: k as f64, y: j as f64, w: 0.1, h: 0.1, oval: rng.pct(60) }).collect())
                .collect();
            let leaks: Vec<Us> = (0..n).filter(|_| rng.pct(10)).map(|k| from + (k as f64 * 1e6 / fps).round() as Us).collect();
            c.face_mask = Some(FaceMask { from, fps, cell: 0.05, frames, ok: leaks.is_empty() && rng.pct(80), leaks, faces: rng.pct(75), picks: vec![] });
        }
        let mut p = Project::new(320, 240, Fps::new(30, 1));
        p.tracks[0].clips = vec![c.clone()];
        let orig = c.face_mask.clone();
        let ctx = |what: &str| format!("种子 {seed:#x} {what}：片段 {}", serde_json::to_string(&c).unwrap_or_default());

        let at = rng.int(c.start + 1, c.end() - 1);
        if let Ok(a) = yunxin_core::apply(&p, &[Op::Freeze { clip: Id::from("v"), at, duration: rng.int(1, 2 * SECOND), id: Some(Id::from("fz")) }]) {
            let (_, fz) = yunxin_core::query::find_clip(&a.project, &Id::from("fz")).expect("定格片段");
            let Source::Freeze { at: m, .. } = fz.source else { panic!("{}", ctx("定格不是定格")) };
            match (&orig, &fz.face_mask) {
                (None, None) => {}
                (Some(o), Some(f)) => {
                    assert_eq!(f.faces, o.faces, "{}", ctx("定格丢了“要挡脸”"));
                    assert!(f.frames.len() <= 1 && f.from == m, "{}", ctx("定格的码只有定格那一帧"));
                    let file_frames = (d as f64 * o.fps / 1e6).round() as i64;
                    let shown = ((m as f64 * o.fps / 1e6).round() as i64).clamp(0, file_frames - 1);
                    let first = ((o.from as f64 * o.fps / 1e6).round() as i64).clamp(0, file_frames - 1);
                    let k = shown - first;
                    let want = (k >= 0 && (k as usize) < o.frames.len()).then(|| o.frames[k as usize].clone());
                    assert_eq!(f.frames.first().cloned(), want, "{}", ctx(&format!("定格在素材 {m}（第 {shown} 帧）挡错了帧")));
                    if f.frames.is_empty() {
                        assert!(!f.ok, "{}", ctx("没扫到的定格不能算查过"));
                    }
                    let rects: Vec<(f64, f64)> = f.frames.iter().flatten().filter(|g| !g.oval).map(|g| (g.x, g.y)).collect();
                    assert!(f.picks.iter().all(|q| q.at == m) && f.picks.iter().map(|q| (q.x, q.y)).eq(rects), "{}", ctx("手动框要钉在定格那一帧"));
                    if o.faces {
                        let mut gate = StillGate::new(&a.project, &dir, &[], FaceCheck::With(&cfg, None));
                        assert!(gate.check(fz.start, &[0; 16], (2, 2), (2, 2), &r).is_err(), "{}", ctx("定格出图没过打码关"));
                    }
                }
                _ => panic!("{}", ctx("定格把打码弄丢或多出来了")),
            }
            froze += 1;
        }

        let new_src = if rng.pct(70) { Source::Video { path: "w.mp4".into(), duration: Some(rng.int(src_out - src_in, 4 * SECOND)) } } else { Source::Freeze { path: "w.mp4".into(), at: rng.int(0, SECOND) } };
        let a = yunxin_core::apply(&p, &[Op::ReplaceSource { clip: Id::from("v"), source: new_src }]).unwrap_or_else(|e| panic!("{}：{}", ctx("换成视频、定格不该失败"), e.message));
        let after = a.project.tracks[0].clips[0].face_mask.clone();
        match &orig {
            Some(o) if o.faces => {
                let m = after.unwrap_or_else(|| panic!("{}", ctx("换素材丢了“要挡脸”")));
                assert!(m.faces && m.frames.is_empty() && !m.ok && m.leaks.is_empty() && m.picks.is_empty(), "{}", ctx("换素材后旧码要作废"));
                let c2 = &a.project.tracks[0].clips[0];
                let mut gate = StillGate::new(&a.project, &dir, &[], FaceCheck::With(&cfg, None));
                assert!(gate.check(c2.start + c2.len() / 2, &[0; 16], (2, 2), (2, 2), &r).is_err(), "{}", ctx("换素材后出图没过打码关"));
                replaced += 1;
            }
            _ => assert!(after.is_none(), "{}", ctx("只框过的换了素材不该留旧框")),
        }
        if orig.is_some() {
            for src in [Source::Image { path: "p.png".into() }, Source::Solid { color: Color([0, 0, 0, 255]) }] {
                assert!(yunxin_core::apply(&p, &[Op::ReplaceSource { clip: Id::from("v"), source: src }]).is_err(), "{}", ctx("打过码的换成了照片"));
            }
        }
    }
    assert!(froze > 1500 && replaced > 1000, "定格 {froze}、换素材 {replaced}");
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn split_cells_tile_the_stage() {
    let mut n = 0u64;
    for w in 16..=400u32 {
        for h in 16..=400u32 {
            let (w, h) = (w as f64, h as f64);
            for &(kind, _, need) in yunxin_engine::picture::SPLITS.iter() {
                let c = yunxin_engine::picture::cells(kind, w, h);
                let ctx = format!("{kind} {w}×{h}：{c:?}");
                assert_eq!(c.len(), need, "{ctx}");
                assert!(c.iter().all(|x| x[2] > 0.0 && x[3] > 0.0 && x[0] >= 0.0 && x[1] >= 0.0 && x[0] + x[2] <= w && x[1] + x[3] <= h), "{ctx}");
                if kind == "pip" {
                    assert_eq!(c[0], [0.0, 0.0, w, h], "{ctx}");
                } else {
                    for (i, a) in c.iter().enumerate() {
                        for b in &c[i + 1..] {
                            let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                            assert!(apart, "{ctx}：格子叠在一起");
                        }
                    }
                    let (x1, y1) = (c.iter().map(|x| x[0] + x[2]).fold(0.0, f64::max), c.iter().map(|x| x[1] + x[3]).fold(0.0, f64::max));
                    assert!(c[0][0] == 0.0 && c[0][1] == 0.0 && x1 == w && y1 == h, "{ctx}：没铺到边");
                }
                n += 1;
            }
        }
    }
    assert_eq!(n, 385 * 385 * 5);
}

#[test]
fn split_cells_stay_positive_on_tiny_stages() {
    for w in 1..16u32 {
        for h in 1..16u32 {
            for &(kind, _, _) in yunxin_engine::picture::SPLITS.iter() {
                let c = yunxin_engine::picture::cells(kind, w as f64, h as f64);
                assert!(c.iter().all(|x| x[2] > 0.0 && x[3] > 0.0), "{kind} {w}×{h}：{c:?}");
            }
        }
    }
}

#[test]
fn cover_fills_the_cell_exactly_and_centres_the_face_when_it_can() {
    let mut rng = Rng::new(0xB211);
    for case in 0..60_000 {
        let (sw, sh) = (rng.int(1, 8000) as f64, rng.int(1, 8000) as f64);
        let (w, h) = (rng.int(64, 4096) as f64, rng.int(64, 4096) as f64);
        let (kind, _, need) = rng.pick(&yunxin_engine::picture::SPLITS);
        let cell = yunxin_engine::picture::cells(kind, w, h)[rng.below(need as u64) as usize];
        let anchor = if rng.pct(15) { yunxin_engine::picture::TOP_THIRD } else { (rng.unit() * 1.6 - 0.3, rng.unit() * 1.6 - 0.3) };
        let flip = (rng.pct(50), rng.pct(50));
        let (x, y, scale, crop) = yunxin_engine::picture::cover(sw, sh, w, h, cell, anchor, flip);
        let ctx = format!("第 {case} 组：素材 {sw}×{sh} 舞台 {w}×{h} 格子 {cell:?} 脸 {anchor:?} 镜像 {flip:?} → ({x}, {y}, {scale}, {crop:?})");
        assert!(scale.is_finite() && scale > 0.0 && x.is_finite() && y.is_finite(), "{ctx}");
        for v in [crop.left, crop.top, crop.right, crop.bottom] {
            assert!((0.0..=1.0).contains(&v), "{ctx}");
        }
        assert!(crop.left + crop.right < 1.0 && crop.top + crop.bottom < 1.0, "{ctx}：裁没了");
        let s = (w / sw).min(h / sh) * scale;
        let (dw, dh) = (sw * s, sh * s);
        let tol = 1e-6 * (dw + dh + w + h);
        assert!((dw * (1.0 - crop.left - crop.right) - cell[2]).abs() < tol && (dh * (1.0 - crop.top - crop.bottom) - cell[3]).abs() < tol, "{ctx}：留下那块不是一格大");
        let left = w / 2.0 + x - dw / 2.0 + if flip.0 { crop.right } else { crop.left } * dw;
        let top = h / 2.0 + y - dh / 2.0 + if flip.1 { crop.bottom } else { crop.top } * dh;
        assert!((left - cell[0]).abs() < tol && (top - cell[1]).abs() < tol, "{ctx}：留下那块没落在格子上（{left}, {top}）");
        let (cx, cy) = (crop.left + (1.0 - crop.left - crop.right) / 2.0, crop.top + (1.0 - crop.top - crop.bottom) / 2.0);
        let (hx, hy) = ((1.0 - crop.left - crop.right) / 2.0, (1.0 - crop.top - crop.bottom) / 2.0);
        let want_x = anchor.0.clamp(hx, 1.0 - hx);
        let want_y = anchor.1.clamp(hy, 1.0 - hy);
        assert!((cx - want_x).abs() < 1e-6 && (cy - want_y).abs() < 1e-6, "{ctx}：中心 ({cx}, {cy}) 应为 ({want_x}, {want_y})");
    }
}


#[test]
fn frame_rate_never_drops_real_frames_up_to_120() {
    let mut n = 0;
    let rates: Vec<(String, f64)> = (1..=240).flat_map(|k| [(format!("{k}/1"), k as f64), (format!("{}/1001", k * 1000), k as f64 * 1000.0 / 1001.0)]).collect();
    for (rs, real) in &rates {
        for (avs, avg) in &rates {
            let s = serde_json::json!({ "width": 64, "height": 48, "r_frame_rate": rs, "avg_frame_rate": avs });
            let f = yunxin_vision::ffmpeg::facts_of_stream(&s).unwrap();
            assert!(f.fps.is_finite() && f.fps > 0.0 && f.fps <= 120.1, "{rs} / {avs} → {f:?}");
            if (real - avg).abs() < 1e-9 && *real <= 120.1 {
                assert!((f.fps - real).abs() < 1e-9 && &f.rate == rs, "{rs} 固定帧率被改成了 {f:?}");
            }
            n += 1;
        }
    }
    assert_eq!(n, 480 * 480);
}

struct Numbered {
    seen: Vec<u64>,
    faces: Vec<u64>,
}
impl FaceDetector for Numbered {
    fn detect(&mut self, bgr: &[u8], _: usize, _: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let px = bgr.len().max(1) as f64;
        let avg = bgr.iter().map(|&v| v as f64).sum::<f64>() / px;
        let k = ((avg * 219.0 / 255.0 - 4.0) / 5.0).round().max(0.0) as u64;
        if self.seen.last() != Some(&k) {
            self.seen.push(k);
        }
        Ok(if self.faces.contains(&k) { vec![FaceBox { x: 0.2, y: 0.2, w: 0.5, h: 0.5, conf: 0.99 }] } else { vec![] })
    }
}

#[test]
fn frame_ranges_check_exactly_the_union_once_in_order() {
    let dir = scratch("ranges");
    let file = dir.join("n.mkv");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=black:size=64x48:rate=10:duration=4", "-vf", "geq=lum='20+5*N':cb=128:cr=128", "-pix_fmt", "yuv444p", "-c:v", "ffv1"])
        .arg(&file)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "造测试视频失败");
    let r = Reporter::silent();
    let mut all = Numbered { seen: vec![], faces: vec![] };
    yunxin_vision::face::check_video_frame_ranges_boxes(&file, &[(0, 40)], &mut all, &r).unwrap();
    assert_eq!(all.seen, (0..40).collect::<Vec<_>>(), "假工具认帧号的办法不对");
    let mut rng = Rng::new(0xB155);
    for case in 0..40 {
        let k = if case % 8 == 0 { rng.int(33, 45) } else { rng.int(0, 6) };
        let ranges: Vec<(u64, u64)> = (0..k)
            .map(|_| {
                let lo = rng.int(0, 39) as u64;
                (lo, (lo as i64 + rng.int(-1, 5)).clamp(0, 40) as u64)
            })
            .collect();
        let mut union: Vec<u64> = ranges.iter().flat_map(|&(a, b)| a..b).collect();
        union.sort_unstable();
        union.dedup();
        let faces: Vec<u64> = (0..40).filter(|_| rng.pct(25)).collect();
        let mut det = Numbered { seen: vec![], faces: faces.clone() };
        let got = yunxin_vision::face::check_video_frame_ranges_boxes(&file, &ranges, &mut det, &r).unwrap();
        assert_eq!(det.seen, union, "第 {case} 组 {ranges:?}：送去找脸的不是并集（或重看、倒着看）");
        let bad: Vec<u64> = got.iter().map(|(n, _)| *n).collect();
        let want: Vec<u64> = union.iter().copied().filter(|n| faces.contains(n)).collect();
        assert_eq!(bad, want, "第 {case} 组 {ranges:?}");
        let mut over = ranges.clone();
        over.push((rng.int(30, 39) as u64, rng.int(41, 60) as u64));
        assert!(yunxin_vision::face::check_video_frame_ranges_boxes(&file, &over, &mut Numbered { seen: vec![], faces: vec![] }, &r).is_err(), "第 {case} 组：要的帧超出成片却没报错");
    }
    let stop = Reporter::silent();
    stop.cancel();
    let e = yunxin_vision::face::check_video_frame_ranges_boxes(&file, &[(0, 40)], &mut Numbered { seen: vec![], faces: vec![] }, &stop).unwrap_err();
    assert_eq!(e.code, yunxin_core::ErrorCode::Cancelled);
    let _ = std::fs::remove_dir_all(&dir);
}


struct PureRed;
impl FaceDetector for PureRed {
    fn detect(&mut self, bgr: &[u8], w: usize, h: usize, _: bool) -> yunxin_core::Result<Vec<FaceBox>> {
        let (mut x0, mut y0, mut x1, mut y1, mut n) = (w, h, 0, 0, 0usize);
        for y in 0..h {
            for x in 0..w {
                let p = (y * w + x) * 3;
                if bgr[p + 2] > 225 && bgr[p + 1] < 40 && bgr[p] < 40 {
                    (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
                }
            }
        }
        Ok(if n < 20 { vec![] } else { vec![FaceBox { x: x0 as f64 / w as f64, y: y0 as f64 / h as f64, w: (x1 + 1 - x0) as f64 / w as f64, h: (y1 + 1 - y0) as f64 / h as f64, conf: 0.95 }] })
    }
}

#[test]
fn a_leaking_export_leaves_nothing_and_a_clean_one_leaves_only_the_film() {
    let cfg = cfg();
    let dir = scratch("e2e-names");
    let r = Reporter::silent();
    let mut rng = Rng::new(0xB097_E2E);
    for case in 0..4 {
        let leak = case < 3;
        let mut c = Clip::new(Id::from("street"), Source::Solid { color: if leak { Color([255, 0, 0, 255]) } else { Color([128, 128, 128, 255]) } }, 0, 0, 500_000);
        c.face_mask = Some(FaceMask { from: 0, fps: 10.0, cell: 0.05, frames: vec![vec![]; 5], ok: true, leaks: vec![], faces: true, picks: vec![] });
        let mut p = Project::new(160, 120, Fps::new(10, 1));
        p.tracks[0].clips = vec![c];
        let out = dir.join(loop {
            let n = name(&mut rng, "mp4");
            if !n.contains(['#', '?']) {
                break n;
            }
        });
        let mut o = yunxin_export::ExportOptions::new(&out);
        o.audio = None;
        let got = export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg, Some(&mut PureRed)), &r);
        let left = dir_is_empty(&dir);
        if leak {
            let e = got.err().expect("漏脸的成片必须拦");
            assert!(e.message.contains("还能认出脸"), "{}", e.message);
            assert!(left.is_empty(), "{out:?}：漏脸却留了文件 {left:?}");
        } else {
            got.unwrap_or_else(|e| panic!("{out:?}：{}", e.message));
            assert_eq!(left, vec![out.file_name().unwrap().to_string_lossy().into_owned()], "只该留正式的成片");
            std::fs::remove_file(&out).unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn moving_block(path: &Path, rate: &str, frames: usize) {
    let (w, h) = (320usize, 240usize);
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "320x240", "-r", rate, "-i", "-", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg");
    {
        use std::io::Write;
        let mut inp = child.stdin.take().unwrap();
        for n in 0..frames {
            let mut buf = vec![128u8; w * h * 3];
            for y in 104..120 {
                for x in 8 + 24 * n..24 + 24 * n {
                    buf[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[255, 0, 0]);
                }
            }
            inp.write_all(&buf).unwrap();
        }
    }
    assert!(child.wait().unwrap().success(), "造测试视频失败");
}

fn exact_plan(fps: f64, frames: usize) -> FaceMask {
    let region = |k: usize| MaskRegion { x: (8.0 + 24.0 * k as f64 - 12.0) / 320.0, y: 92.0 / 240.0, w: 40.0 / 320.0, h: 40.0 / 240.0, oval: false };
    FaceMask { from: 0, fps, cell: 0.15, frames: (0..frames).map(|k| vec![region(k)]).collect(), ok: true, leaks: vec![], faces: true, picks: vec![] }
}

fn export_moving(dir: &Path, file: &str, rate: &str, fps: f64, start: Us) -> yunxin_core::Result<()> {
    let frames = 12;
    moving_block(&dir.join(file), rate, frames);
    let d = (frames as f64 * 1e6 / fps).round() as Us;
    let mut c = Clip::new(Id::from("street"), Source::Video { path: file.into(), duration: Some(d) }, start, 0, d - (1e6 / fps) as Us);
    c.face_mask = Some(exact_plan(fps, frames));
    let mut p = Project::new(320, 240, Fps::new(30, 1));
    p.tracks[0].clips = vec![c];
    let mut o = yunxin_export::ExportOptions::new(dir.join(format!("{file}-{start}.mp4")));
    o.audio = None;
    export_project_checked(&p, dir, &o, FaceCheck::With(&cfg(), Some(&mut PureRed)), &Reporter::silent()).map(|_| ())
}

#[test]
fn exact_per_frame_mask_exports_when_frames_line_up() {
    let dir = scratch("e2e-lineup");
    export_moving(&dir, "m30.mp4", "30", 30.0, 0).unwrap_or_else(|e| panic!("帧对得上时应该导得出：{}", e.message));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mask_frame_matches_the_decoded_frame_for_2997_in_30() {
    let dir = scratch("e2e-2997");
    let got = export_moving(&dir, "m2997.mp4", "30000/1001", 30000.0 / 1001.0, 0);
    let _ = std::fs::remove_dir_all(&dir);
    got.unwrap_or_else(|e| panic!("逐帧对准的打码被当成漏脸：{}", e.message));
}

#[test]
fn mask_frame_matches_the_decoded_frame_for_off_grid_start() {
    let dir = scratch("e2e-offgrid");
    let got = export_moving(&dir, "m30.mp4", "30", 30.0, 10_000);
    let _ = std::fs::remove_dir_all(&dir);
    got.unwrap_or_else(|e| panic!("逐帧对准的打码被当成漏脸：{}", e.message));
}


#[test]
fn export_works_for_names_with_hash_or_question_mark() {
    let cfg = cfg();
    let dir = scratch("hash");
    for nm in ["a#b.mp4", "a?b.mp4"] {
        let mut p = Project::new(160, 120, Fps::new(10, 1));
        p.tracks[0].clips = vec![Clip::new(Id::from("s"), Source::Solid { color: Color([128, 128, 128, 255]) }, 0, 0, 300_000)];
        let mut o = yunxin_export::ExportOptions::new(dir.join(nm));
        o.audio = None;
        let got = export_project_checked(&p, &dir, &o, FaceCheck::With(&cfg, None), &Reporter::silent());
        assert!(got.is_ok(), "{nm}：{}", got.err().map(|e| e.message).unwrap_or_default());
    }
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn frame_and_box_entries_respect_the_scanned_moment() {
    let dir = scratch("entries");
    let mut s = yunxin_engine::Session::create(&dir, "打码入口", cfg()).unwrap();
    let r = Reporter::silent();
    let main = s.project().tracks[0].id.clone();
    let mut rng = Rng::new(0xB190);
    let (mut refused, mut passed, mut box_no, mut box_yes) = (0, 0, 0, 0);
    for case in 0..80 {
        let old: Vec<Id> = s.project().tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        if !old.is_empty() {
            s.apply(&[Op::Delete { clips: old, ripple: false }], "清空").unwrap();
        }
        let d = rng.int(500_000, 3_000_000);
        let freeze = rng.pct(25);
        let mut c = if freeze {
            Clip::new(Id::from("c"), Source::Freeze { path: "v.mp4".into(), at: rng.int(0, d) }, 0, 0, rng.int(200_000, 1_500_000))
        } else {
            let src_in = if rng.pct(40) { 0 } else { rng.when(0, d / 2) };
            let src_out = if rng.pct(40) { d } else { rng.int(src_in + 100_000, d) }.min(d).max(src_in + 100_000);
            let mut c = Clip::new(Id::from("c"), Source::Video { path: "v.mp4".into(), duration: Some(d) }, 0, src_in, src_out);
            c.reverse = rng.pct(30);
            c.speed = Speed::Constant(rng.pick(&[1.0, 1.0, 0.5, 2.0]));
            c
        };
        if rng.pct(80) {
            let from = match c.source {
                Source::Freeze { at, .. } => at,
                _ => rng.when(0, c.src_in + 300_000),
            };
            let fps = rng.pick(&[10.0, 25.0, 30.0]);
            let n = rng.int(0, ((c.src_out - from).max(0) as f64 * fps / 1e6).ceil() as i64 + 1) as usize;
            c.face_mask = Some(FaceMask { from, fps, cell: 0.05, frames: vec![vec![]; n], ok: true, leaks: vec![], faces: rng.pct(80), picks: vec![] });
        }
        s.apply(&[Op::AddClip { track: main.clone(), clip: c }], "放").unwrap();
        let c = s.project().tracks[0].clips[0].clone();
        let before = s.project().clone();
        let ctx = |what: &str| format!("第 {case} 组 {what}：片段 {}", serde_json::to_string(&c).unwrap_or_default());

        if !freeze {
            let t = rng.int(c.start, c.end());
            let got = s.run("yunxin.pic-frame", &serde_json::json!({ "at": t as f64 / 1e6 }), &r);
            let m = c.moment_at(t.min(c.end() - 1));
            let d = match c.source {
                Source::Video { duration, .. } => duration,
                _ => None,
            };
            let unscanned = c.face_mask.as_ref().is_some_and(|f| {
                let first = yunxin_core::still_frame(f.from, f.fps, d);
                let shown = yunxin_core::video_frame(m, f.fps, d);
                f.faces && (d.is_some_and(|d| f.from >= d) || shown < first || shown >= first + f.frames.len() as f64)
            });
            let msg = got.err().map(|e| e.message).unwrap_or_default();
            assert_eq!(msg.contains("没扫过"), unscanned, "{}：时刻 {t}（素材 {m}）回 {msg}", ctx("截画面"));
            if unscanned { refused += 1 } else { passed += 1 }
            assert_eq!(s.project(), &before, "{}", ctx("截画面不该改草稿"));
        }

        let at = rng.int(-200_000, d + 300_000);
        let got = s.run("yunxin.pic-mask", &serde_json::json!({ "kind": "box", "clips": ["c"], "at": at as f64 / 1e6, "box": { "x": 0.2, "y": 0.2, "w": 0.3, "h": 0.2 } }), &r);
        let at = yunxin_core::secs(at as f64 / 1e6);
        let near = |a: Us, b: Us| at >= a - 50_000 && at <= b + 50_000;
        let ok_time = match c.source {
            Source::Freeze { at: still, .. } => near(still, still) || near(c.src_in, c.src_out),
            _ => near(c.src_in, c.src_out),
        };
        let msg = got.err().map(|e| e.message).unwrap_or_default();
        assert_eq!(!msg.contains("不在这个片段里"), ok_time, "{}：框在素材 {at} 回 {msg}", ctx("框一块"));
        assert_eq!(s.project(), &before, "{}", ctx("没框成不该改草稿"));
        if ok_time { box_yes += 1 } else { box_no += 1 }
    }
    assert!(refused > 5 && passed > 20 && box_no > 5 && box_yes > 20, "截画面拦 {refused}、放 {passed}；框一块不认 {box_no}、认 {box_yes}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn split_frames_each_cell_on_the_biggest_masked_face() {
    let dir = scratch("split");
    let mut s = yunxin_engine::Session::create(&dir, "分屏取景", cfg()).unwrap();
    let mut rng = Rng::new(0xB211);
    let mut faced = 0;
    for case in 0..25 {
        let (w, h) = rng.pick(&[(1080u32, 1920u32), (1920, 1080), (720, 720), (1280, 720), (640, 1136)]);
        let mut p = s.project().clone();
        p.stage.width = w;
        p.stage.height = h;
        p.tracks.truncate(1);
        p.tracks[0].clips.clear();
        let (kind, _, need) = rng.pick(&yunxin_engine::picture::SPLITS);
        let mut want = Vec::new();
        for i in 0..need {
            let len = rng.int(300_000, 1_500_000);
            let mut c = Clip::new(Id::from(format!("s{i}").as_str()), Source::Solid { color: Color([100, 100, 100, 255]) }, i as Us * 2 * SECOND, 0, len);
            let mut anchor = yunxin_engine::picture::TOP_THIRD;
            if rng.pct(80) {
                let regions: Vec<MaskRegion> = (0..rng.int(1, 3)).map(|_| MaskRegion { x: rng.unit() * 0.8, y: rng.unit() * 0.8, w: 0.02 + rng.unit() * 0.2, h: 0.02 + rng.unit() * 0.2, oval: true }).collect();
                let covers_mid = rng.pct(80);
                let n = if covers_mid { (len as f64 * 10.0 / 1e6).ceil() as usize + 1 } else { 1 };
                c.face_mask = Some(FaceMask { from: 0, fps: 10.0, cell: 0.05, frames: vec![regions.clone(); n], ok: true, leaks: vec![], faces: true, picks: vec![] });
                if covers_mid || len / 2 < 100_000 {
                    let g = regions.iter().copied().fold(regions[0], |a, b| if b.w * b.h > a.w * a.h { b } else { a });
                    anchor = (g.x + g.w / 2.0, g.y + g.h / 2.0);
                    faced += 1;
                }
            }
            want.push(anchor);
            p.tracks[0].clips.push(c);
        }
        s.apply(&[Op::SetProject { path: "/stage/width".into(), value: serde_json::json!(w) }, Op::SetProject { path: "/stage/height".into(), value: serde_json::json!(h) }], "舞台").unwrap();
        let old: Vec<Id> = s.project().tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        let mut ops: Vec<Op> = if old.is_empty() { vec![] } else { vec![Op::Delete { clips: old, ripple: false }] };
        let main = s.project().tracks[0].id.clone();
        ops.extend(p.tracks[0].clips.iter().map(|c| Op::AddClip { track: main.clone(), clip: c.clone() }));
        s.apply(&ops, "放").unwrap();
        let ids: Vec<String> = (0..need).map(|i| format!("s{i}")).collect();
        let rep = s.run("yunxin.pic-split", &serde_json::json!({ "kind": kind, "clips": ids }), &Reporter::silent()).unwrap_or_else(|e| panic!("第 {case} 组 {kind}：{}", e.message));
        let cells = yunxin_engine::picture::cells(kind, w as f64, h as f64);
        for (i, cell) in cells.iter().enumerate() {
            let (_, c) = yunxin_core::query::find_clip(s.project(), &Id::from(format!("s{i}").as_str())).unwrap();
            let k = &c.visual.crop;
            let ctx = format!("第 {case} 组 {kind} {w}×{h} 第 {i} 格 {cell:?} 脸 {:?}：缩放 {} 裁 {k:?}；{}", want[i], c.visual.transform.scale_x, rep.text());
            let (hx, hy) = ((1.0 - k.left - k.right) / 2.0, (1.0 - k.top - k.bottom) / 2.0);
            let (cx, cy) = (k.left + hx, k.top + hy);
            assert!((cx - want[i].0.clamp(hx, 1.0 - hx)).abs() < 1e-6 && (cy - want[i].1.clamp(hy, 1.0 - hy)).abs() < 1e-6, "{ctx}：留下那块的中心不是脸");
            let dw = w as f64 * c.visual.transform.scale_x;
            let dh = h as f64 * c.visual.transform.scale_y;
            assert!((dw * 2.0 * hx - cell[2]).abs() < 1e-6 * dw && (dh * 2.0 * hy - cell[3]).abs() < 1e-6 * dh, "{ctx}：留下那块不是一格大");
        }
    }
    assert!(faced > 20, "按脸取景的太少：{faced}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn split_then_off_restores_every_clip() {
    let dir = scratch("splitoff");
    let mut s = yunxin_engine::Session::create(&dir, "分屏往返", cfg()).unwrap();
    let mut rng = Rng::new(0xB212);
    for case in 0..20 {
        let (w, h) = rng.pick(&[(1080u32, 1920u32), (1920, 1080), (720, 720)]);
        s.apply(&[Op::SetProject { path: "/stage/width".into(), value: serde_json::json!(w) }, Op::SetProject { path: "/stage/height".into(), value: serde_json::json!(h) }], "舞台").unwrap();
        let old: Vec<Id> = s.project().tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        let main = s.project().tracks[0].id.clone();
        let mut ops: Vec<Op> = if old.is_empty() { vec![] } else { vec![Op::Delete { clips: old, ripple: false }] };
        let (kind, _, need) = rng.pick(&yunxin_engine::picture::SPLITS);
        for i in 0..need {
            let mut c = Clip::new(Id::from(format!("s{i}").as_str()), Source::Solid { color: Color([90, 90, 90, 255]) }, i as Us * 2 * SECOND + rng.int(0, 3) * 100_000, 0, rng.int(300_000, 1_500_000));
            let t = &mut c.visual.transform;
            (t.x, t.y, t.scale_x, t.scale_y) = (rng.int(-300, 300) as f64, rng.int(-300, 300) as f64, 0.5 + rng.unit(), 0.5 + rng.unit());
            (t.flip_h, t.flip_v) = (rng.pct(30), rng.pct(30));
            c.visual.crop = yunxin_core::Crop { left: rng.unit() * 0.2, top: rng.unit() * 0.2, right: rng.unit() * 0.2, bottom: rng.unit() * 0.2 };
            c.visual.corner_radius = rng.unit() * 0.3;
            ops.push(Op::AddClip { track: main.clone(), clip: c });
        }
        s.apply(&ops, "放").unwrap();
        let snap = |s: &yunxin_engine::Session| -> Vec<(Id, Id, Us, Vec<f64>, (bool, bool))> {
            (0..need).map(|i| {
                let id = Id::from(format!("s{i}").as_str());
                let (t, c) = yunxin_core::query::find_clip(s.project(), &id).unwrap();
                let (t0, k) = (&c.visual.transform, &c.visual.crop);
                (id, t.id.clone(), c.start, vec![t0.x, t0.y, t0.scale_x, t0.scale_y, t0.rotation, k.left, k.top, k.right, k.bottom, c.visual.corner_radius], (t0.flip_h, t0.flip_v))
            }).collect()
        };
        let before = snap(&s);
        let ids: Vec<String> = (0..need).map(|i| format!("s{i}")).collect();
        let r = Reporter::silent();
        s.run("yunxin.pic-split", &serde_json::json!({ "kind": kind, "clips": ids }), &r).unwrap_or_else(|e| panic!("第 {case} 组 {kind}：{}", e.message));
        if rng.pct(50) {
            let again = yunxin_engine::picture::SPLITS.iter().filter(|x| x.2 == need).map(|x| x.0).collect::<Vec<_>>();
            let k2 = rng.pick(&again);
            s.run("yunxin.pic-split", &serde_json::json!({ "kind": k2, "clips": ids }), &r).unwrap_or_else(|e| panic!("第 {case} 组 {k2}：{}", e.message));
        }
        s.run("yunxin.pic-split", &serde_json::json!({ "kind": "off", "clips": ids }), &r).unwrap_or_else(|e| panic!("第 {case} 组 off：{}", e.message));
        let after = snap(&s);
        for (a, b) in after.iter().zip(&before) {
            assert!((&a.0, &a.1, a.2, a.4) == (&b.0, &b.1, b.2, b.4) && a.3.iter().zip(&b.3).all(|(x, y)| (x - y).abs() < 1e-9), "第 {case} 组 {kind} {w}×{h}：去掉分屏没原样回来：{a:?} 应为 {b:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn frame_entry_uses_other_clips_masks_only_when_they_cover_the_moment() {
    let dir = scratch("entry-other");
    let ok = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=64x48:rate=10:duration=3", "-pix_fmt", "yuv420p"])
        .arg(dir.join("v.mp4"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "造不出测试视频（要有 ffmpeg）");
    let mut s = yunxin_engine::Session::create(&dir, "别段的码", cfg()).unwrap();
    let r = Reporter::silent();
    let main = s.project().tracks[0].id.clone();
    let mut rng = Rng::new(0xB175_0001);
    let (mut gated, mut free) = (0, 0);
    for case in 0..60 {
        let old: Vec<Id> = s.project().tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        if !old.is_empty() {
            s.apply(&[Op::Delete { clips: old, ripple: false }], "清空").unwrap();
        }
        let a = Clip::new(Id::from("a"), Source::Video { path: "v.mp4".into(), duration: Some(3 * SECOND) }, 0, 0, SECOND);
        let mut b = Clip::new(Id::from("b"), Source::Video { path: "v.mp4".into(), duration: Some(3 * SECOND) }, 5 * SECOND, 0, SECOND);
        let from = rng.int(0, 2_000_000);
        let n = rng.int(0, 30) as usize;
        b.face_mask = Some(FaceMask { from, fps: 10.0, cell: 0.05, frames: vec![vec![]; n], ok: true, leaks: vec![], faces: true, picks: vec![] });
        s.apply(&[Op::AddClip { track: main.clone(), clip: a }, Op::AddClip { track: main.clone(), clip: b.clone() }], "放").unwrap();
        let t = rng.int(0, 900_000);
        let got = s.run("yunxin.pic-frame", &serde_json::json!({ "at": t as f64 / 1e6 }), &r);
        let first = (from + 50_000) / 100_000;
        let covered = (first..first + n as Us).contains(&((t + 1) / 100_000));
        if covered {
            let e = got.err().unwrap_or_else(|| panic!("第 {case} 组：别段的码（起点 {from}，{n} 帧）盖到这一刻 {t}，却直接给了图"));
            assert!(e.message.contains("人脸模型"), "第 {case} 组：{}", e.message);
            gated += 1;
        } else {
            got.unwrap_or_else(|e| panic!("第 {case} 组：别段的码（起点 {from}，{n} 帧）盖不到这一刻 {t}，不该拦：{}", e.message));
            free += 1;
        }
    }
    assert!(gated > 8 && free > 8, "两种都要碰到：拦 {gated}、放 {free}");
    let _ = std::fs::remove_dir_all(&dir);
}
