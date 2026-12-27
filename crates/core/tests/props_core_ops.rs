
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use yunxin_core::*;

type Res<T> = std::result::Result<T, String>;

const S: Us = SECOND;
const MS: Us = 1_000;


#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Rng((z ^ (z >> 31)) | 1)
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
        if hi <= lo { lo } else { lo + self.below((hi - lo) as u64 + 1) as i64 }
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn pick<T: Clone>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize].clone()
    }
    fn idx(&mut self, n: usize) -> usize {
        self.below(n as u64) as usize
    }
}


fn vid(path: &str, dur: Option<Us>) -> Source {
    Source::Video { path: path.into(), duration: dur }
}
fn aud(path: &str, dur: Option<Us>) -> Source {
    Source::Audio { path: path.into(), duration: dur, stream: None }
}
fn txt(s: &str) -> Source {
    Source::Text(Box::new(TextContent { text: s.into(), ..Default::default() }))
}
fn cue_src(s: &str) -> Source {
    Source::Cue(CueContent { text: s.into(), words: vec![], second: None })
}

const KINDS: [TrackKind; 6] = [TrackKind::Video, TrackKind::Text, TrackKind::Audio, TrackKind::Sticker, TrackKind::Caption, TrackKind::Effect];
const PICTURE: [Prop; 8] = [Prop::X, Prop::Y, Prop::ScaleX, Prop::Rotation, Prop::Opacity, Prop::Brightness, Prop::CropLeft, Prop::Blur];

fn gen_len(r: &mut Rng) -> Us {
    match r.below(14) {
        0 => r.int(2, 3_000),
        1 => r.int(1, 4) * 33_333,
        2 => r.int(1, 30) * 100 * MS + r.int(0, 999),
        _ => r.int(1, 40) * 100 * MS,
    }
}

fn gen_speed(r: &mut Rng) -> Speed {
    match r.below(100) {
        0..=72 => Speed::Constant(1.0),
        73..=95 => Speed::Constant(r.pick(&[0.5, 2.0, 1.5, 0.25, 3.0, 0.1, 10.0, 0.3, 100.0])),
        _ => Speed::Curve(r.pick(&[vec![[0.0, 1.0], [0.5, 2.0], [1.0, 1.0]], vec![[0.0, 0.5], [1.0, 3.0]]])),
    }
}

fn label(r: &mut Rng) -> String {
    match r.below(10) {
        0 => String::new(),
        1 => "🎬 高潮".into(),
        2 => "a\"b\\c\n\t</x>".into(),
        3 => "\u{0}\u{7f}\u{200b}\u{202e}右到左".into(),
        4 => "长".repeat(r.int(100, 3000) as usize),
        5 => " ".into(),
        _ => format!("标记{}", r.below(1000)),
    }
}

fn color(r: &mut Rng) -> Color {
    Color([r.below(256) as u8, r.below(256) as u8, r.below(256) as u8, if r.chance(50) { 255 } else { r.below(256) as u8 }])
}

fn gen_clip(r: &mut Rng, kind: TrackKind, id: &str, start: Us) -> Clip {
    let len = gen_len(r);
    let av = kind == TrackKind::Audio || (kind == TrackKind::Video && r.chance(80));
    let mut c = if av {
        let path = r.pick(&["a.mp4", "b.mp4", "bgm.mp3"]);
        let src_in = if r.chance(20) { 0 } else { r.int(0, 300) * 100 * MS + if r.chance(10) { r.int(1, 999) } else { 0 } };
        let dur = match r.below(10) {
            0 => None,
            1 => Some(src_in + len),
            _ => Some((src_in + len).max(60 * S)),
        };
        let source = if kind == TrackKind::Audio { aud(path, dur) } else { vid(path, dur) };
        let mut c = Clip::new(id.into(), source, start, src_in, src_in + len);
        c.speed = gen_speed(r);
        c.reverse = r.chance(10);
        if c.len() <= 0 {
            c.speed = Speed::Constant(1.0);
        }
        c
    } else {
        let source = match kind {
            TrackKind::Video => Source::Image { path: "p.png".into() },
            TrackKind::Text => txt("字"),
            TrackKind::Sticker => Source::Sticker { name: "星".into() },
            TrackKind::Caption => cue_src("句"),
            TrackKind::Effect => Source::Effect { name: "shake".into(), params: Default::default() },
            TrackKind::Audio => unreachable!(),
        };
        Clip::new(id.into(), source, start, 0, len)
    };
    if r.chance(18) {
        for _ in 0..r.int(1, 3) {
            let prop = if kind == TrackKind::Audio || r.chance(20) { Prop::Volume } else { r.pick(&PICTURE) };
            let at = if r.chance(85) { c.src_in + r.int(0, c.src_len()) } else { c.src_out + r.int(-2 * c.src_len(), 2 * c.src_len()) };
            let ease = r.pick(&[Ease::Linear, Ease::Hold, Ease::EaseIn]);
            c.keyframes.entry(prop).or_default().push(Keyframe { at, value: r.int(0, 8) as f64 * 0.25, ease });
        }
    }
    if r.chance(10) {
        c.audio.fade_in = r.int(0, c.len());
        c.audio.fade_out = r.int(0, c.len());
    }
    c
}

fn tidy(p: Project) -> Option<Project> {
    apply(&p, &[Op::SetProject { path: "/name".into(), value: json!("草稿") }]).ok().map(|a| a.project)
}

fn gen_project(r: &mut Rng) -> Project {
    loop {
        let fps = r.pick(&[Fps::new(30, 1), Fps::new(25, 1), Fps::new(24, 1), Fps::new(30000, 1001), Fps::new(60, 1)]);
        let mut p = Project::new(1080, 1920, fps);
        p.settings = EditSettings { magnet: r.chance(60), linkage: r.chance(70) };
        p.next_id = 100;
        for k in 0..r.int(0, 4) {
            let kind = r.pick(&KINDS);
            p.tracks.push(Track::new(format!("t{}", k + 2).into(), kind));
        }
        if p.tracks.len() > 1 && r.chance(15) {
            let main = p.tracks.remove(0);
            let at = r.idx(p.tracks.len() + 1);
            p.tracks.insert(at, main);
        }
        let mut n = 0;
        for ti in 0..p.tracks.len() {
            let (main, kind) = (p.tracks[ti].main, p.tracks[ti].kind);
            let packed = main && p.settings.magnet;
            let mut at = if packed || r.chance(50) { 0 } else { r.int(0, 50) * 100 * MS };
            for _ in 0..r.int(0, if main { 5 } else { 3 }) {
                n += 1;
                let c = gen_clip(r, kind, &format!("c{n}"), at);
                at = c.end();
                if !packed && r.chance(50) {
                    at += r.int(1, 30) * 100 * MS;
                }
                p.tracks[ti].clips.push(c);
            }
            if kind == TrackKind::Video {
                for i in 1..p.tracks[ti].clips.len() {
                    let (a, b) = (&p.tracks[ti].clips[i - 1], &p.tracks[ti].clips[i]);
                    if a.end() == b.start && r.chance(25) {
                        let d = (a.len().min(b.len()) / 2).max(1);
                        p.tracks[ti].clips[i].transition = Some(Transition { kind: "dissolve".into(), duration: d });
                    }
                }
            }
        }
        let ids: Vec<(usize, usize)> = p.tracks.iter().enumerate().flat_map(|(ti, t)| (0..t.clips.len()).map(move |ci| (ti, ci))).collect();
        for g in 0..r.int(0, 2) {
            if ids.len() >= 2 {
                for _ in 0..r.int(2, 3) {
                    let (ti, ci) = r.pick(&ids);
                    p.tracks[ti].clips[ci].link = Some(format!("g{g}").into());
                }
            }
        }
        for i in 0..r.int(0, 3) {
            let color = r.chance(50).then(|| color(r));
            p.markers.push(Marker { id: format!("m{i}").into(), at: r.int(0, 300) * 100 * MS, label: label(r), color });
        }
        for t in &mut p.tracks {
            t.locked = r.chance(if t.main { 6 } else { 12 });
        }
        if let Some(q) = tidy(p) {
            return q;
        }
    }
}

fn pick_time(r: &mut Rng, clips: &[&Clip]) -> Us {
    if !clips.is_empty() && r.chance(75) {
        let c = clips[r.idx(clips.len())];
        let (s, e) = (c.start, c.end());
        match r.below(9) {
            0 => s,
            1 => e,
            2 => s + 1,
            3 => e - 1,
            4 => (s + e) / 2,
            5 => s + r.int(0, (e - s).max(0)),
            6 => s - r.int(1, 500 * MS),
            7 => e + r.int(1, 500 * MS),
            _ => s + 33_333,
        }
    } else {
        match r.below(6) {
            0 => 0,
            1 => -r.int(1, S),
            _ => r.int(0, 30 * S),
        }
    }
}

fn gen_op(r: &mut Rng, p: &Project) -> Op {
    let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
    let cid = |r: &mut Rng| -> Id { if clips.is_empty() || r.chance(3) { "nope".into() } else { clips[r.idx(clips.len())].id.clone() } };
    let cids = |r: &mut Rng, n: i64| -> Vec<Id> { (0..r.int(1, n)).map(|_| cid(r)).collect() };
    let track = |r: &mut Rng| -> &Track { &p.tracks[r.idx(p.tracks.len())] };
    let tid = |r: &mut Rng| -> Id { if r.chance(3) { "t-nope".into() } else { track(r).id.clone() } };
    let mid = |r: &mut Rng| -> Id { if p.markers.is_empty() || r.chance(10) { "m-nope".into() } else { p.markers[r.idx(p.markers.len())].id.clone() } };
    let new_clip = |r: &mut Rng, kind: TrackKind, at: Us| -> Clip {
        let kind = if r.chance(88) { kind } else { r.pick(&KINDS) };
        let mut c = gen_clip(r, kind, "", at);
        if r.chance(15) {
            c.id = if clips.is_empty() || r.chance(50) { format!("n{}", r.below(1000)).into() } else { clips[r.idx(clips.len())].id.clone() };
        }
        c
    };
    match r.below(41) {
        0 => Op::AddTrack {
            kind: r.pick(&KINDS),
            at: r.chance(60).then(|| r.idx(p.tracks.len() + 2)),
            name: String::new(),
            id: r.chance(20).then(|| if r.chance(50) { "tn".into() } else { tid(r) }),
        },
        1 => Op::RemoveTrack { track: tid(r) },
        2 => Op::MoveTrack { track: tid(r), to: r.idx(p.tracks.len() + 2) },
        3 => {
            let path = r.pick(&["/locked", "/hidden", "/muted", "/main", "/solo", "/name"]);
            let value = if path == "/name" { json!("新名字") } else { json!(r.chance(50)) };
            Op::SetTrack { track: tid(r), path: path.into(), value }
        }
        4 | 5 | 6 => {
            let t = track(r);
            let (tid, kind) = (t.id.clone(), t.kind);
            let at = pick_time(r, &clips);
            let clip = new_clip(r, kind, at.max(0));
            match r.below(3) {
                0 => Op::AddClip { track: tid, clip },
                1 => Op::InsertClip { track: tid, at, clip },
                _ => Op::OverwriteClip { track: tid, at, clip },
            }
        }
        7 | 8 => Op::Split { clip: cid(r), at: pick_time(r, &clips) },
        9 | 10 => Op::Delete { clips: cids(r, 2), ripple: r.chance(50) },
        11 | 12 => Op::Trim { clip: cid(r), edge: r.pick(&[Edge::Start, Edge::End]), to: pick_time(r, &clips), ripple: r.chance(50) },
        13 => {
            let id = cid(r);
            let by = match clips.iter().find(|c| c.id == id) {
                Some(c) if r.chance(50) => r.pick(&[-c.src_in, -c.src_in - 1, 60 * S - c.src_out, 60 * S - c.src_out + 1]),
                _ => r.int(-2 * S, 2 * S),
            };
            Op::Slip { clip: id, by }
        }
        14 | 15 => Op::Move { clip: cid(r), start: pick_time(r, &clips), track: r.chance(25).then(|| tid(r)) },
        16 => Op::SetSpeed { clip: cid(r), speed: gen_speed(r), ripple: r.chance(50) },
        17 => {
            let a = pick_time(r, &clips).max(if r.chance(90) { 0 } else { -S });
            let b = if r.chance(92) { a + r.int(1, 3 * S) } else { a - r.int(0, S) };
            Op::CutRange { start: a, end: b }
        }
        18 => {
            let (path, value) = r.pick(&[
                ("/visual/opacity", json!(0.5)),
                ("/visual/opacity", json!(1.5)),
                ("/name", json!("改名")),
                ("/audio/volume", json!(2.0)),
                ("/visual/transform/x", json!(-120.5)),
                ("/disabled", json!(true)),
                ("/start", json!(0)),
            ]);
            Op::Set { clip: cid(r), path: path.into(), value }
        }
        19 | 20 => Op::SetKeyframe {
            clip: cid(r),
            prop: if r.chance(20) { Prop::Volume } else { r.pick(&PICTURE) },
            at: pick_time(r, &clips),
            value: r.int(-4, 8) as f64 * 0.25,
            ease: r.pick(&[Ease::Linear, Ease::Hold, Ease::EaseOut]),
        },
        21 => {
            let have: Vec<(&Clip, Prop, Us)> = clips.iter().flat_map(|c| c.keyframes.iter().flat_map(move |(prop, ks)| ks.iter().filter_map(move |k| c.time_of_moment(k.at).map(|t| (*c, *prop, t))))).collect();
            if !have.is_empty() && r.chance(80) {
                let (c, prop, at) = have[r.idx(have.len())];
                Op::RemoveKeyframe { clip: c.id.clone(), prop, at }
            } else {
                Op::RemoveKeyframe { clip: cid(r), prop: r.pick(&PICTURE), at: pick_time(r, &clips) }
            }
        }
        22 => Op::AddTransition { clip: cid(r), kind: "dissolve".into(), duration: r.int(-1, 2 * S) },
        23 => Op::RemoveTransition { clip: cid(r) },
        24 => Op::Freeze { clip: cid(r), at: pick_time(r, &clips), duration: r.int(0, 3 * S), id: None },
        25 => Op::Reverse { clip: cid(r) },
        26 => Op::Mirror { clip: cid(r), vertical: r.chance(50) },
        27 => Op::Rotate { clip: cid(r), degrees: r.pick(&[90.0, -90.0, 45.5, 180.0, 270.0, 1e6, -720.25]) },
        28 => Op::Crop { clip: cid(r), crop: Crop { left: r.int(0, 6) as f64 / 10.0, top: 0.0, right: r.int(0, 6) as f64 / 10.0, bottom: 0.1 } },
        29 => {
            let source = match r.below(4) {
                0 => vid("b.mp4", Some(r.pick(&[2 * S, 60 * S, 600 * S]))),
                1 => Source::Image { path: "q.png".into() },
                2 => aud("c.mp3", Some(90 * S)),
                _ => txt("换"),
            };
            Op::ReplaceSource { clip: cid(r), source }
        }
        30 => {
            let s = pick_time(r, &clips);
            Op::AddCue { track: tid(r), cue: CueInput { start: s, end: s + r.int(-1, 2 * S), text: "字幕".into(), words: vec![], second: None }, id: None }
        }
        31 => Op::EditCue { clip: cid(r), text: Some("改".into()), words: None, second: r.chance(50).then(String::new) },
        32 => Op::Link { clips: cids(r, 3) },
        33 => Op::Unlink { clips: cids(r, 2) },
        34 => {
            if r.chance(50) {
                Op::MakeCompound { clips: cids(r, 3), id: None }
            } else {
                Op::BreakCompound { clip: cid(r) }
            }
        }
        35 => Op::Duplicate { clips: cids(r, 2) },
        36 => {
            let board: Vec<Clip> = if clips.is_empty() { vec![] } else { (0..r.int(1, 2)).map(|_| clips[r.idx(clips.len())].clone()).collect() };
            Op::Paste { track: tid(r), at: pick_time(r, &clips), clips: board }
        }
        37 => Op::DetachAudio { clip: cid(r), id: None },
        38 => {
            let (path, value) = r.pick(&[("/settings/magnet", json!(true)), ("/settings/magnet", json!(false)), ("/settings/linkage", json!(true)), ("/settings/linkage", json!(false))]);
            Op::SetProject { path: path.into(), value }
        }
        39 => match r.below(4) {
            0 => Op::AddMarker { at: pick_time(r, &clips), label: label(r), id: None },
            1 => Op::RemoveMarker { marker: mid(r) },
            2 => Op::RenameMarker { marker: mid(r), label: label(r) },
            _ => Op::SetMarker { marker: mid(r), at: r.chance(50).then(|| pick_time(r, &clips)), color: r.chance(50).then(|| color(r)) },
        },
        _ => {
            let tl = |r: &mut Rng| -> Id { if p.timelines.is_empty() || r.chance(10) { "tl-nope".into() } else { p.timelines[r.idx(p.timelines.len())].id.clone() } };
            match r.below(5) {
                0 => Op::AddTimeline { name: None, id: None },
                1 => Op::SwitchTimeline { timeline: tl(r) },
                2 => Op::DuplicateTimeline { timeline: None, name: None, id: None },
                3 => Op::NestTimeline { timeline: tl(r), track: None, at: pick_time(r, &clips).max(0), id: None },
                _ => Op::OpenCompound { clip: cid(r), id: None },
            }
        }
    }
}


fn find<'a>(p: &'a Project, id: &str) -> Option<&'a Clip> {
    query::find_clip(p, &id.into()).map(|x| x.1)
}

fn id_list(p: &Project) -> Vec<String> {
    fn walk(tracks: &[Track], out: &mut Vec<String>) {
        for t in tracks {
            out.push(t.id.0.clone());
            for c in &t.clips {
                out.push(c.id.0.clone());
                if let (None, Source::Compound { tracks }) = (&c.timeline, &c.source) {
                    walk(tracks, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.tracks, &mut out);
    out.extend(p.markers.iter().map(|m| m.id.0.clone()));
    for tl in &p.timelines {
        out.push(tl.id.0.clone());
        if let Some(b) = &tl.body {
            walk(&b.tracks, &mut out);
            out.extend(b.markers.iter().map(|m| m.id.0.clone()));
        }
    }
    out
}

fn link_ids(p: &Project) -> HashSet<String> {
    p.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.link.as_ref().map(|l| l.0.clone())).collect()
}

fn shape(p: &Project) -> Res<()> {
    let mains: Vec<&Track> = p.tracks.iter().filter(|t| t.main).collect();
    if mains.len() > 1 || mains.iter().any(|t| t.kind != TrackKind::Video) {
        return Err("主轨不止一条或不是视频轨".into());
    }
    for t in &p.tracks {
        for (i, c) in t.clips.iter().enumerate() {
            if c.start < 0 || c.len() <= 0 || c.src_in >= c.src_out {
                return Err(format!("{}：{} {} {} {}", c.id, c.start, c.len(), c.src_in, c.src_out));
            }
            if i > 0 {
                let prev = &t.clips[i - 1];
                if prev.start > c.start || prev.end() > c.start {
                    return Err(format!("{} 上 {}（{}–{}）和 {}（{}–{}）重叠或没排好", t.id, prev.id, prev.start, prev.end(), c.id, c.start, c.end()));
                }
            }
            if let Some(tr) = &c.transition {
                let ok = t.kind == TrackKind::Video && i > 0 && t.clips[i - 1].end() == c.start && tr.duration > 0 && tr.duration <= t.clips[i - 1].len().min(c.len());
                if !ok {
                    return Err(format!("{} 的转场不在合法的接缝上：{tr:?}", c.id));
                }
            }
            if c.keyframes.values().any(|ks| ks.is_empty() || ks.windows(2).any(|w| w[0].at > w[1].at)) {
                return Err(format!("{} 的关键帧没排好或有空表", c.id));
            }
            if !(0..=c.len()).contains(&c.audio.fade_in) || !(0..=c.len()).contains(&c.audio.fade_out) {
                return Err(format!("{} 的淡入淡出超出片段", c.id));
            }
        }
    }
    if p.markers.windows(2).any(|w| w[0].at > w[1].at) {
        return Err("标记没排好".into());
    }
    let mut seen = HashSet::new();
    for id in id_list(p) {
        if !seen.insert(id.clone()) {
            return Err(format!("id {id} 重复"));
        }
    }
    Ok(())
}

fn packed(t: &Track) -> bool {
    let mut at = 0;
    t.clips.iter().all(|c| {
        let ok = c.start == at;
        at = c.end();
        ok
    })
}

fn main_track(p: &Project) -> Option<&Track> {
    p.tracks.iter().find(|t| t.main)
}

fn json_close(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(i), Some(j)) => i == j,
            _ => {
                let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
                x == y || (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0)
            }
        },
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_close(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| json_close(p, q))),
        _ => a == b,
    }
}

fn touches_timelines(op: &Op) -> bool {
    matches!(op, Op::AddTimeline { .. } | Op::DuplicateTimeline { .. } | Op::RenameTimeline { .. } | Op::RemoveTimeline { .. } | Op::SwitchTimeline { .. } | Op::MoveTimeline { .. } | Op::OpenCompound { .. } | Op::Patch(_))
}

fn keeps_clips(op: &Op) -> bool {
    !matches!(
        op,
        Op::RemoveTrack { .. } | Op::OverwriteClip { .. } | Op::Delete { .. } | Op::CutRange { .. } | Op::SetCues { .. } | Op::MakeCompound { .. } | Op::BreakCompound { .. }
    ) && !touches_timelines(op)
}

fn clip_ids(p: &Project) -> BTreeSet<String> {
    p.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.0.clone()).collect()
}

fn try_apply(p: &Project, ops: &[Op]) -> Res<Result<Applied>> {
    catch_unwind(AssertUnwindSafe(|| apply(p, ops))).map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}

fn check_step(before: &Project, ops: &[Op], done: &Applied) -> Res<()> {
    let after = &done.project;
    let back = apply(after, &done.inverse).map_err(|e| format!("撤销失败：{e}"))?.project;
    if &back != before || back.to_json() != before.to_json() {
        return Err("撤销后跟原来不一样".into());
    }
    let again = apply(&back, &apply(after, &done.inverse).unwrap().inverse).map_err(|e| format!("重做失败：{e}"))?.project;
    if &again != after {
        return Err("重做后跟改完的不一样".into());
    }
    shape(after).map_err(|e| format!("改完不合规矩：{e}"))?;
    let json = after.to_json();
    let loaded = Project::from_json(&json).map_err(|e| format!("存盘后读不回来：{e}"))?;
    if !json_close(&serde_json::to_value(&loaded).unwrap(), &serde_json::to_value(after).unwrap()) {
        return Err("存盘再读回来变了".into());
    }
    let twice = apply(before, ops).map_err(|e| format!("第二次做失败了：{e}"))?;
    if &twice.project != after || twice.created != done.created {
        return Err("同样的操作做两次结果不一样".into());
    }
    let mut old: HashSet<String> = id_list(before).into_iter().collect();
    old.extend(link_ids(before));
    let mut fresh = HashSet::new();
    for id in &done.created {
        if old.contains(&id.0) || !fresh.insert(id.0.clone()) {
            return Err(format!("created 里的 {id} 以前就有或者重复了"));
        }
    }
    if !ops.iter().any(touches_timelines) {
        for t in before.tracks.iter().filter(|t| t.locked) {
            let unlocked = ops.iter().any(|o| matches!(o, Op::SetTrack { track, path, .. } if track == &t.id && path == "/locked"));
            if unlocked {
                continue;
            }
            match after.tracks.iter().find(|x| x.id == t.id) {
                Some(a) if Track { main: false, ..a.clone() } == Track { main: false, ..t.clone() } => {}
                _ => return Err(format!("锁着的轨道 {} 被改了", t.id)),
            }
        }
    }
    if !ops.iter().any(touches_timelines) && before.settings.magnet {
        if let (Some(m0), Some(m1)) = (main_track(before), main_track(after)) {
            if !m0.locked && packed(m0) && after.settings.magnet && !m1.locked && !packed(m1) {
                let seams: Vec<(Us, Us)> = m1.clips.iter().map(|c| (c.start, c.end())).collect();
                return Err(format!("磁吸主轨不再首尾相接：{seams:?}"));
            }
        }
    }
    if ops.iter().all(keeps_clips) {
        let (a, b) = (clip_ids(before), clip_ids(after));
        if let Some(lost) = a.difference(&b).next() {
            return Err(format!("片段 {lost} 丢了"));
        }
    }
    Ok(())
}


#[test]
fn every_op_on_random_drafts_keeps_the_rules() {
    const CASES: u64 = 2_000;
    let mut fails: Vec<String> = Vec::new();
    let (mut ok_steps, mut err_steps) = (0usize, 0usize);
    for seed in 0..CASES {
        let mut r = Rng::new(seed);
        let p0 = gen_project(&mut r);
        let mut ops = Vec::new();
        let mut cur = p0.clone();
        let mut seq_err = false;
        let mut seq_created = Vec::new();
        for _ in 0..r.int(1, 3) {
            let op = gen_op(&mut r, &cur);
            match try_apply(&cur, std::slice::from_ref(&op)) {
                Err(panic) => {
                    fails.push(format!("种子 {seed}：崩了（{panic}）\n操作：{}", serde_json::to_string(&op).unwrap()));
                    seq_err = true;
                    ops.push(op);
                    break;
                }
                Ok(Err(_)) => {
                    err_steps += 1;
                    seq_err = true;
                    ops.push(op);
                    break;
                }
                Ok(Ok(done)) => {
                    ok_steps += 1;
                    if let Err(why) = check_step(&cur, std::slice::from_ref(&op), &done) {
                        fails.push(format!("种子 {seed}：{why}\n操作：{}\n之前：{}", serde_json::to_string(&op).unwrap(), brief(&cur)));
                    }
                    seq_created.extend(done.created.clone());
                    cur = done.project;
                    ops.push(op);
                }
            }
        }
        match try_apply(&p0, &ops) {
            Err(panic) => fails.push(format!("种子 {seed}：整批做崩了（{panic}）")),
            Ok(Err(_)) if seq_err => {}
            Ok(Ok(batch)) if !seq_err => {
                if batch.project != cur || batch.created != seq_created {
                    fails.push(format!("种子 {seed}：一批做跟一步步做结果不一样\n{}", serde_json::to_string(&ops).unwrap()));
                } else if let Err(why) = check_step(&p0, &ops, &batch) {
                    fails.push(format!("种子 {seed}（整批）：{why}\n{}", serde_json::to_string(&ops).unwrap()));
                }
            }
            Ok(x) => fails.push(format!("种子 {seed}：一批做{}，一步步做{}\n{}", if x.is_ok() { "成了" } else { "失败" }, if seq_err { "失败" } else { "成了" }, serde_json::to_string(&ops).unwrap())),
        }
    }
    println!("成功 {ok_steps} 步、报错 {err_steps} 步");
    assert!(ok_steps > 1_000, "成功的步太少（{ok_steps}），生成器没攻到点子上");
    assert!(fails.is_empty(), "{} 个反例，前几个：\n{}", fails.len(), fails.iter().take(40).map(|f| f.lines().take(2).collect::<Vec<_>>().join(" | ")).collect::<Vec<_>>().join("\n\n"));
}


fn magnet_main(r: &mut Rng, speeds: &[f64], curves: bool) -> Project {
    loop {
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.next_id = 100;
        let mut at = 0;
        for i in 0..r.int(1, 5) {
            let mut c = Clip::new(format!("c{i}").into(), vid("a.mp4", Some(600 * S)), at, r.int(0, 100) * 100 * MS, 0);
            c.src_out = c.src_in + gen_len(r);
            c.speed = if curves && r.chance(15) { Speed::Curve(vec![[0.0, 1.0], [0.5, 3.0], [1.0, 1.5]]) } else { Speed::Constant(r.pick(speeds)) };
            if c.len() <= 0 {
                c.speed = Speed::Constant(1.0);
            }
            at = c.end();
            p.tracks[0].clips.push(c);
        }
        if let Some(q) = tidy(p) {
            return q;
        }
    }
}

fn gap_ops(r: &mut Rng, p: &Project) -> Op {
    let clips: Vec<&Clip> = p.tracks[0].clips.iter().collect();
    let a = pick_time(r, &clips).max(0);
    if r.chance(50) {
        Op::CutRange { start: a, end: a + r.int(1, 2 * S) }
    } else {
        Op::OverwriteClip { track: "t1".into(), at: a, clip: Clip::new(Id::default(), vid("b.mp4", Some(60 * S)), a, 0, r.int(1, 30) * 100 * MS + r.int(0, 9)) }
    }
}

fn gapless_after(p: &Project, op: &Op) -> Res<()> {
    match apply(p, std::slice::from_ref(op)) {
        Err(_) => Ok(()),
        Ok(done) if packed(&done.project.tracks[0]) => Ok(()),
        Ok(done) => Err(format!("{}\n之后：{:?}", serde_json::to_string(op).unwrap(), done.project.tracks[0].clips.iter().map(|c| (c.start, c.end())).collect::<Vec<_>>())),
    }
}

#[test]
fn magnet_main_stays_gapless_after_cut_range_and_overwrite_at_normal_or_fast_speed() {
    for seed in 0..1_500 {
        let mut r = Rng::new(0x6A9_0000 + seed);
        let p = magnet_main(&mut r, &[1.0, 1.0, 1.5, 2.0, 3.0, 7.0, 10.0, 100.0], true);
        let op = gap_ops(&mut r, &p);
        if let Err(e) = gapless_after(&p, &op) {
            panic!("种子 {seed}：主轨留了缝：{e}");
        }
    }
}

#[test]
fn magnet_main_stays_gapless_after_cut_range_and_overwrite_at_slow_speed() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut c = Clip::new("c1".into(), vid("a.mp4", Some(60 * S)), 0, 0, 40_001);
    c.speed = Speed::Constant(0.5);
    p.tracks[0].clips.push(c);
    let fill = Clip::new(Id::default(), vid("b.mp4", Some(60 * S)), 3, 0, S);
    let mut errs = Vec::new();
    for op in [Op::OverwriteClip { track: "t1".into(), at: 3, clip: fill }, Op::CutRange { start: 3, end: 10 }] {
        errs.extend(gapless_after(&p, &op).err());
    }
    for seed in 0..1_500 {
        let mut r = Rng::new(0x6A9_1000 + seed);
        let p = magnet_main(&mut r, &[0.1, 0.25, 0.3, 0.5, 0.75], false);
        let op = gap_ops(&mut r, &p);
        errs.extend(gapless_after(&p, &op).err().map(|e| format!("种子 {seed}：{e}")));
    }
    assert!(errs.is_empty(), "{} 个反例，头一个：{}", errs.len(), errs[0]);
}


fn marker_project(r: &mut Rng) -> Project {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.next_id = 100;
    p.tracks[0].clips.push(Clip::new("c1".into(), vid("a.mp4", Some(60 * S)), 0, 0, 10 * S));
    for i in 0..r.int(0, 6) {
        let at = match r.below(4) {
            0 => 0,
            1 => 2 * S,
            _ => r.int(0, 20 * S),
        };
        let color = r.chance(60).then(|| color(r));
        p.markers.push(Marker { id: format!("m{i}").into(), at, label: label(r), color });
    }
    tidy(p).unwrap()
}

#[test]
fn rename_marker_changes_only_the_label() {
    for seed in 0..2_000u64 {
        let mut r = Rng::new(0xB041_0000 + seed);
        let (p, target, new_label) = if seed == 0 {
            let mut p = Project::new(1080, 1920, Fps::new(30, 1));
            p.markers.push(Marker { id: "m1".into(), at: 2 * S, label: "旧".into(), color: Some(Color([255, 0, 0, 255])) });
            (p, Id::from("m1"), "新的字".to_string())
        } else {
            let p = marker_project(&mut r);
            let target = if p.markers.is_empty() || r.chance(10) { Id::from("m-nope") } else { p.markers[r.idx(p.markers.len())].id.clone() };
            let l = label(&mut r);
            (p, target, l)
        };
        let op = Op::RenameMarker { marker: target.clone(), label: new_label.clone() };
        let back: Op = serde_json::from_value(serde_json::to_value(&op).unwrap()).unwrap();
        assert_eq!(back, op, "种子 {seed}");
        match p.markers.iter().position(|m| m.id == target) {
            None => {
                let e = apply(&p, &[op]).unwrap_err();
                assert_eq!(e.code, ErrorCode::NotFound, "种子 {seed}：{e}");
            }
            Some(i) => {
                let done = apply(&p, &[op]).unwrap_or_else(|e| panic!("种子 {seed}：{e}"));
                let mut want = p.clone();
                want.markers[i].label = new_label.clone();
                assert_eq!(done.project, want, "种子 {seed}：除了名字别的都不该动");
                assert_eq!(apply(&done.project, &done.inverse).unwrap().project.to_json(), p.to_json(), "种子 {seed}：撤销");
                let loaded = Project::from_json(&done.project.to_json()).unwrap();
                assert_eq!(loaded.markers, want.markers, "种子 {seed}：存盘读回");
                let at = r.int(0, 30 * S);
                let moved = apply(&want, &[Op::SetMarker { marker: target.clone(), at: Some(at), color: None }]).unwrap().project;
                let m = moved.markers.iter().find(|m| m.id == target).unwrap();
                assert_eq!((m.at, m.color, &m.label), (at, want.markers[i].color, &new_label), "种子 {seed}：拖动");
                let c = color(&mut r);
                let tinted = apply(&want, &[Op::SetMarker { marker: target.clone(), at: None, color: Some(c) }]).unwrap().project;
                let m = tinted.markers.iter().find(|m| m.id == target).unwrap();
                assert_eq!((m.at, m.color, &m.label), (want.markers[i].at, Some(c), &new_label), "种子 {seed}：改颜色");
                assert_eq!(apply(&want, &[Op::SetMarker { marker: target.clone(), at: None, color: None }]).unwrap().project, want, "种子 {seed}：什么都没给");
            }
        }
    }
}


fn lev(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
    }
    d[a.len()][b.len()]
}

fn sample_value(f: &Value) -> Value {
    match f["type"].as_str().unwrap() {
        "id" => json!("c1"),
        "ids" => json!(["c1"]),
        "integer" => json!(1),
        "number" => json!(1.5),
        "bool" => json!(true),
        "string" => json!("x"),
        "enum" => f["values"][0].clone(),
        "any" => Value::Null,
        t @ ("object" | "array") => {
            let one = match f["of"].as_str().unwrap().trim_end_matches("[]") {
                "Clip" => json!({ "source": { "type": "image", "path": "a.png" }, "start": 0, "src_out": 1_000_000 }),
                "Speed" => json!({ "constant": 2.0 }),
                "Crop" => json!({ "left": 0.1 }),
                "Source" => json!({ "type": "image", "path": "b.png" }),
                "CueInput" => json!({ "start": 0, "end": 1, "text": "x" }),
                "WordTime" => json!({ "text": "x", "start": 0, "end": 1 }),
                other => panic!("没见过的类型 {other}"),
            };
            if t == "array" { json!([one]) } else { one }
        }
        t => panic!("没见过的字段类型 {t}"),
    }
}

fn op_table() -> Vec<(String, Vec<String>, Value)> {
    let m = ops_manifest::manifest();
    m["ops"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, spec)| {
            let fields: Vec<String> = spec["fields"].as_object().unwrap().keys().cloned().collect();
            let mut v = json!({ "op": name });
            for k in spec["required"].as_array().unwrap() {
                let k = k.as_str().unwrap();
                v[k] = sample_value(&spec["fields"][k]);
            }
            (name.clone(), fields, v)
        })
        .collect()
}

fn unknown_name(r: &mut Rng, known: &[String]) -> String {
    let k = r.pick(known);
    let mut cs: Vec<char> = k.chars().collect();
    let letter = (b'a' + r.below(26) as u8) as char;
    match r.below(12) {
        0 if cs.len() > 1 => {
            cs.remove(r.idx(cs.len()));
        }
        1 => cs.insert(r.idx(cs.len() + 1), letter),
        2 => {
            let i = r.idx(cs.len());
            cs[i] = letter;
        }
        3 if cs.len() > 1 => {
            let i = r.idx(cs.len() - 1);
            cs.swap(i, i + 1);
        }
        4 => return k.to_uppercase(),
        5 => return format!("{k}s"),
        6 => return format!("_{k}"),
        7 => return (0..r.int(1, 12)).map(|_| (b'a' + r.below(26) as u8) as char).collect(),
        8 => return r.pick(&["片段", "时间", "", " ", "clip\n", "\u{0}", "Ripple", "🎬", "op2"]).to_string(),
        _ => return format!("{k}{}", r.below(10)),
    }
    cs.into_iter().collect()
}

fn expected_guess(f: &str, known: &[String]) -> Option<String> {
    known.iter().map(|k| (lev(f, k), k.as_str())).min().filter(|(d, k)| *d <= 2.max(k.chars().count() / 3)).map(|(_, k)| k.to_string())
}

#[test]
fn unknown_op_fields_are_rejected_with_the_nearest_spelling() {
    let table = op_table();
    assert!(table.len() >= 48, "操作少了：{}", table.len());
    for (name, _, sample) in &table {
        serde_json::from_value::<Op>(sample.clone()).unwrap_or_else(|e| panic!("{name} 的必填样子读不进来：{e}\n{sample}"));
    }
    let e = serde_json::from_value::<Op>(json!({ "op": "delete", "clips": ["c1"], "rippl": true })).unwrap_err().to_string();
    assert!(e.starts_with("delete 没有 rippl 这一项，是不是 ripple？"), "{e}");
    let mut r = Rng::new(0xB042);
    let mut cases = 0;
    for (name, known, sample) in &table {
        for _ in 0..150 {
            let f = unknown_name(&mut r, known);
            if known.contains(&f) || f == "op" {
                continue;
            }
            cases += 1;
            let mut v = sample.clone();
            v[f.as_str()] = r.pick(&[json!(1), json!("x"), json!(true), Value::Null, json!([]), json!({})]);
            let msg = match serde_json::from_value::<Op>(v.clone()) {
                Ok(op) => panic!("{name} 带了不认得的字段 {f:?} 照样读进来了：{op:?}"),
                Err(e) => e.to_string(),
            };
            assert!(msg.starts_with(&format!("{name} 没有 {f} 这一项")), "{f:?}：{msg}");
            let listed: BTreeSet<&str> = msg.rsplit_once("它认得：").map(|x| x.1.trim_end_matches('）')).unwrap_or("").split('、').collect();
            assert_eq!(listed, known.iter().map(String::as_str).collect::<BTreeSet<_>>(), "{name} {f:?}：{msg}");
            match expected_guess(&f, known) {
                Some(g) => assert!(msg.contains(&format!("，是不是 {g}？")), "{name} {f:?} 该提示 {g}：{msg}"),
                None => assert!(!msg.contains("是不是"), "{name} {f:?} 差得远不该猜：{msg}"),
            }
            let mut batch: Vec<Value> = (0..r.int(0, 4)).map(|_| table[r.idx(table.len())].2.clone()).collect();
            batch.insert(r.idx(batch.len() + 1), v);
            assert!(serde_json::from_value::<Vec<Op>>(Value::Array(batch)).is_err(), "{name} {f:?}：一批里有错的照样读进来了");
        }
    }
    println!("不认得的字段 {cases} 个");
    assert!(cases > 5_000, "{cases}");
    let batch: Vec<Value> = table.iter().map(|t| t.2.clone()).collect();
    assert_eq!(serde_json::from_value::<Vec<Op>>(Value::Array(batch)).unwrap().len(), table.len());
}

#[test]
fn unknown_field_names_with_backticks_are_reported_verbatim() {
    let msg = serde_json::from_value::<Op>(json!({ "op": "delete", "clips": ["c1"], "a`b": 1 })).unwrap_err().to_string();
    assert!(msg.starts_with("delete 没有 a`b 这一项") && msg.ends_with("它认得：clips、ripple）"), "{msg}");
}

#[test]
fn misspelled_fields_inside_op_objects_are_rejected_too() {
    let cases = [
        json!({ "op": "add_clip", "track": "t1", "clip": { "source": { "type": "image", "path": "a.png" }, "start": 0, "src_out": 1_000_000, "revrese": true } }),
        json!({ "op": "paste", "track": "t1", "at": 0, "clips": [{ "source": { "type": "image", "path": "a.png" }, "start": 0, "src_out": 1_000_000, "disbled": true }] }),
        json!({ "op": "crop", "clip": "c1", "crop": { "lfet": 0.3 } }),
        json!({ "op": "add_cue", "track": "t1", "cue": { "start": 0, "end": 1, "text": "x", "secnod": "two" } }),
        json!({ "op": "replace_source", "clip": "c1", "source": { "type": "video", "path": "b.mp4", "duraton": 5_000_000 } }),
        json!({ "op": "set_cues", "track": "t1", "cues": [{ "start": 0, "end": 1, "text": "x", "words": [{"start":0,"end":1,"text":"x","star":0}] }] }),
        json!({ "op": "add_clip", "track": "t1", "clip": { "source": { "type": "image", "path": "a.png" }, "start": 0, "src_out": 1_000_000, "visual": {"transform": {"scalee_x":1.0}} } }),
    ];
    let taken: Vec<String> = cases.iter().filter(|v| serde_json::from_value::<Op>((*v).clone()).is_ok()).map(|v| v.to_string()).collect();
    assert!(taken.is_empty(), "这些带拼错字段的操作照样读进来了：\n{}", taken.join("\n"));
    let mut clip = cases[0]["clip"].clone();
    clip["id"] = json!("c1");
    let old = json!({"version":1, "stage":{"width":640,"height":480}, "tracks":[{"id":"t1","kind":"video","clips":[clip]}]});
    let p = Project::from_json(&old.to_string()).unwrap();
    let op = Op::Set { clip:"c1".into(), path:"/visual/crop".into(), value:json!({"left":0.1,"lfet":0.2}) };
    assert!(apply(&p, &[op]).unwrap_err().message.contains("lfet"));
    clip.as_object_mut().unwrap().remove("revrese");
    clip["disabled"] = json!(false);
    clip["link"] = Value::Null;
    clip["source"] = json!({"type":"template","template":"x","params":{"unlisted/key":1}});
    assert!(serde_json::from_value::<Op>(json!({"op":"add_clip","track":"t1","clip":clip})).is_ok());
}


#[test]
fn slip_moves_only_the_window_of_the_same_file_and_pins_picture_keyframes() {
    let mut ok_cases = 0;
    for seed in 0..1_500u64 {
        let mut r = Rng::new(0xB081_0000 + seed);
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings = EditSettings { magnet: r.chance(50), linkage: r.chance(50) };
        p.next_id = 100;
        let orig = seed == 0;
        let dur = if orig { Some(5 * S) } else if r.chance(15) { None } else { Some(r.int(1, 240) * 250 * MS + r.int(0, 999)) };
        let d = dur.unwrap_or(120 * S);
        let src_len = if orig { 2 * S } else { (r.int(1, 40) * 100 * MS).min(d) };
        let src_in = if orig { S } else { r.int(0, d - src_len) };
        let start = if orig { 2 * S } else { r.int(0, 50) * 100 * MS };
        let speed = if orig { 1.0 } else { r.pick(&[1.0, 1.0, 2.0, 0.5, 3.0, 0.25]) };
        let lead_audio = !orig && r.chance(20);
        let add = |p: &mut Project, kind: TrackKind, tid: &str, c: Clip, locked: bool| {
            let mut t = Track::new(tid.into(), kind);
            t.locked = locked;
            t.clips.push(c);
            p.tracks.push(t);
        };
        let mut lead = Clip::new("v".into(), if lead_audio { aud("a.mp4", dur) } else { vid("a.mp4", dur) }, start, src_in, src_in + src_len);
        lead.speed = Speed::Constant(speed);
        lead.reverse = !orig && r.chance(20);
        let lead_locked = !orig && r.chance(5);
        add(&mut p, if lead_audio { TrackKind::Audio } else { TrackKind::Video }, "tv", lead.clone(), lead_locked);
        let mut members = vec!["v"];
        if orig || r.chance(60) {
            let off = if r.chance(50) { 0 } else { r.int(-src_in, d - src_in - src_len) };
            let mut a = Clip::new("a".into(), aud("a.mp4", dur), start, src_in + off, src_in + off + src_len);
            a.speed = lead.speed.clone();
            add(&mut p, TrackKind::Audio, "ta", a, false);
            members.push("a");
        }
        if orig || r.chance(50) {
            add(&mut p, TrackKind::Video, "to", Clip::new("o".into(), vid("other.mp4", Some(5 * S)), start, S, 3 * S), false);
            members.push("o");
        }
        if !orig && r.chance(40) {
            add(&mut p, TrackKind::Video, "ti", Clip::new("i".into(), Source::Image { path: "a.mp4".into() }, start, 0, 2 * S), false);
            members.push("i");
        }
        if !orig && r.chance(40) {
            add(&mut p, TrackKind::Video, "tw", Clip::new("w".into(), vid("a.mp4", dur), start, src_in, src_in + src_len), r.chance(30));
            members.push("w");
        }
        for t in &mut p.tracks {
            for c in &mut t.clips {
                if members.contains(&c.id.as_str()) && members.len() > 1 {
                    c.link = Some("g1".into());
                }
                if orig && c.id.as_str() == "v" {
                    c.keyframes.insert(Prop::X, vec![Keyframe { at: 1_500_000, value: 100.0, ease: Ease::Linear }]);
                    c.keyframes.insert(Prop::Opacity, vec![Keyframe { at: 2_500_000, value: 0.5, ease: Ease::Linear }]);
                    c.keyframes.insert(Prop::Volume, vec![Keyframe { at: 2 * S, value: 0.3, ease: Ease::Linear }]);
                } else if !orig && matches!(c.source, Source::Video { .. } | Source::Audio { .. }) {
                    for _ in 0..r.int(0, 4) {
                        let prop = if r.chance(30) { Prop::Volume } else { r.pick(&PICTURE) };
                        let at = c.src_in + r.int(-c.src_len() / 2, c.src_len() * 3 / 2);
                        c.keyframes.entry(prop).or_default().push(Keyframe { at, value: r.int(0, 4) as f64, ease: Ease::Linear });
                    }
                }
            }
        }
        let Some(p) = tidy(p) else { continue };
        let lead = find(&p, "v").unwrap().clone();
        let by = if orig {
            S
        } else {
            match r.below(8) {
                0 => -lead.src_in,
                1 => d - lead.src_out,
                2 => -lead.src_in - 1,
                3 => d - lead.src_out + 1,
                4 => 0,
                5 => r.int(-lead.src_in, d - lead.src_out),
                _ => r.int(-2 * S, 2 * S),
            }
        };
        let locked = |id: &str| query::find_clip(&p, &id.into()).unwrap().0.locked;
        let movers: Vec<&Clip> = members
            .iter()
            .filter(|m| **m == "v" || (members.len() > 1 && !locked(m)))
            .map(|m| find(&p, m).unwrap())
            .filter(|c| matches!(&c.source, Source::Video { path, .. } | Source::Audio { path, .. } if path == "a.mp4"))
            .collect();
        let out_of_range = movers.iter().any(|c| c.src_in + by < 0 || c.source.duration().is_some_and(|d| c.src_out + by > d));
        let res = apply(&p, &[Op::Slip { clip: "v".into(), by }]);
        let ctx = format!("种子 {seed}：by {by}，{}", brief(&p));
        if lead_locked {
            assert_eq!(res.unwrap_err().code, ErrorCode::Locked, "{ctx}");
            continue;
        }
        if out_of_range {
            let e = res.expect_err(&ctx);
            assert!(e.message.contains("出了素材"), "{ctx}：{e}");
            continue;
        }
        let done = res.unwrap_or_else(|e| panic!("{ctx}：不该报错：{e}"));
        ok_cases += 1;
        let q = &done.project;
        for t in &p.tracks {
            for c in &t.clips {
                let now = find(q, c.id.as_str()).unwrap_or_else(|| panic!("{ctx}：{} 没了", c.id));
                if !movers.iter().any(|m| m.id == c.id) {
                    assert_eq!(now, c, "{ctx}：{} 不该动", c.id);
                    continue;
                }
                let mut want = c.clone();
                want.src_in += by;
                want.src_out += by;
                for (prop, keys) in &mut want.keyframes {
                    if *prop != Prop::Volume {
                        keys.iter_mut().for_each(|k| k.at += by);
                    }
                }
                assert_eq!(now, &want, "{ctx}：{} 挪得不对", c.id);
                assert_eq!((now.start, now.len()), (c.start, c.len()), "{ctx}");
                for (prop, keys) in &c.keyframes {
                    for (k0, k1) in keys.iter().zip(&now.keyframes[prop]) {
                        if *prop != Prop::Volume {
                            if let Some(t) = c.time_of_moment(k0.at) {
                                assert_eq!(now.time_of_moment(k1.at), Some(t), "{ctx}：{prop:?} 关键帧跑位了");
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(q.markers, p.markers);
        assert_eq!(q.tracks.len(), p.tracks.len());
        assert_eq!(apply(q, &done.inverse).unwrap().project.to_json(), p.to_json(), "{ctx}：撤销");
    }
    assert!(ok_cases > 500, "挪成功的用例太少：{ok_cases}");
}


fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-core-ops-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn listing(dir: &std::path::Path) -> BTreeSet<String> {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

#[test]
fn saving_any_draft_reads_back_the_same_and_failures_keep_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("save");
    let names = ["a.yxproj", "草稿 1.yxproj", "🎬片子.yxproj", "it's \"q\".yxproj", "no_ext", "v1.2.3.yxproj", "  空格  .yxproj", &format!("{}.yxproj", "长".repeat(60))];
    let mut r = Rng::new(0xB121);
    for seed in 0..64u64 {
        let mut p = gen_project(&mut r);
        for _ in 0..r.int(0, 3) {
            if let Ok(d) = apply(&p, &[gen_op(&mut r, &p)]) {
                p = d.project;
            }
        }
        let name = names[(seed as usize) % names.len()];
        let f = dir.join(name);
        let before = listing(&dir);
        p.save(&f).unwrap_or_else(|e| panic!("种子 {seed} 存 {name:?}：{e}"));
        let loaded = Project::load(&f).unwrap();
        assert!(json_close(&serde_json::to_value(&loaded).unwrap(), &serde_json::to_value(&p).unwrap()), "种子 {seed}：读回来变了");
        let mut want = before.clone();
        want.insert(name.to_string());
        assert_eq!(listing(&dir), want, "种子 {seed}：多了别的文件");
    }
    let target = dir.join("dir.yxproj");
    std::fs::create_dir_all(target.join("inside")).unwrap();
    let before = listing(&dir);
    let e = Project::new(1080, 1920, Fps::new(30, 1)).save(&target).unwrap_err();
    assert_eq!(e.code, ErrorCode::Io);
    assert!(target.join("inside").is_dir() && listing(&dir) == before, "目标是文件夹：留了东西 {:?}", listing(&dir));
    assert_eq!(Project::new(1080, 1920, Fps::new(30, 1)).save(dir.join("没有/a.yxproj")).unwrap_err().code, ErrorCode::Io);
    assert!(!dir.join("没有").exists());
    let ro = dir.join("只读");
    std::fs::create_dir_all(&ro).unwrap();
    let f = ro.join("a.yxproj");
    let old = gen_project(&mut r);
    old.save(&f).unwrap();
    let bytes = std::fs::read(&f).unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
    let res = gen_project(&mut r).save(&f);
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(res.unwrap_err().code, ErrorCode::Io);
    assert_eq!(std::fs::read(&f).unwrap(), bytes, "只读文件夹：旧文件被动了");
    assert_eq!(listing(&ro), ["a.yxproj".to_string()].into(), "只读文件夹：留了临时文件");
    std::fs::remove_dir_all(&dir).unwrap();
}


fn layouts(n: i64) -> Vec<Vec<(i64, i64)>> {
    fn go(x: i64, n: i64, cur: &mut Vec<(i64, i64)>, out: &mut Vec<Vec<(i64, i64)>>) {
        if x >= n {
            out.push(cur.clone());
            return;
        }
        go(x + 1, n, cur, out);
        for e in x + 1..=n {
            cur.push((x, e));
            go(e, n, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    go(0, n, &mut Vec::new(), &mut out);
    out
}

#[test]
fn cut_range_on_every_small_layout_matches_the_hand_rule() {
    const U: Us = MS;
    let lays = layouts(6);
    assert_eq!(lays.len(), 233);
    let mut cases = 0;
    for rev in [false, true] {
        for lay in &lays {
            let mut p = Project::new(1080, 1920, Fps::new(30, 1));
            p.settings.magnet = false;
            p.next_id = 100;
            for (i, &(s, e)) in lay.iter().enumerate() {
                let src_in = (100 + 10 * i as i64) * U;
                let mut c = Clip::new(format!("c{i}").into(), vid("a.mp4", Some(1_000 * U)), s * U, src_in, src_in + (e - s) * U);
                c.reverse = rev;
                p.tracks[0].clips.push(c);
            }
            let mut lockt = Track::new("tl".into(), TrackKind::Text);
            lockt.locked = true;
            lockt.clips.push(Clip::new("x".into(), txt("锁"), U, 0, 4 * U));
            p.tracks.push(lockt);
            p.markers = (0..=7).map(|k| Marker { id: format!("m{k}").into(), at: k * U, label: String::new(), color: None }).collect();
            let p = tidy(p).unwrap();
            for a in 0..=7 {
                for b in a + 1..=7 {
                    cases += 1;
                    let (aa, bb, d) = (a * U, b * U, (b - a) * U);
                    let f = |x: Us| if x <= aa { x } else if x <= bb { aa } else { x - d };
                    let done = apply(&p, &[Op::CutRange { start: aa, end: bb }]).unwrap_or_else(|e| panic!("{lay:?} 拿掉 {a}–{b}：{e}"));
                    let q = &done.project;
                    let mut want: Vec<(String, Us, Us, Us)> = Vec::new();
                    for c in &p.tracks[0].clips {
                        let (s, e, si, so) = (c.start, c.end(), c.src_in, c.src_out);
                        let id = c.id.0.clone();
                        let keep = |x: Us, y: Us| if rev { (so - y, so - x) } else { (si + x, si + y) };
                        if e <= aa {
                            want.push((id, s, si, so));
                        } else if s >= bb {
                            want.push((id, s - d, si, so));
                        } else if s >= aa && e <= bb {
                        } else if s < aa && e > bb {
                            let (l0, l1) = keep(0, aa - s);
                            let (r0, r1) = keep(bb - s, e - s);
                            want.push((id, s, l0, l1));
                            want.push(("新".into(), aa, r0, r1));
                        } else if s < aa {
                            let (l0, l1) = keep(0, aa - s);
                            want.push((id, s, l0, l1));
                        } else {
                            let (r0, r1) = keep(bb - s, e - s);
                            want.push((id, aa, r0, r1));
                        }
                    }
                    let got: Vec<(String, Us, Us, Us)> = q.tracks[0]
                        .clips
                        .iter()
                        .map(|c| (if done.created.contains(&c.id) { "新".into() } else { c.id.0.clone() }, c.start, c.src_in, c.src_out))
                        .collect();
                    assert_eq!(got, want, "倒放 {rev} 摆法 {lay:?} 拿掉 {a}–{b}");
                    assert_eq!(q.markers.iter().map(|m| m.at).collect::<Vec<_>>(), p.markers.iter().map(|m| f(m.at)).collect::<Vec<_>>(), "标记 {lay:?} {a}–{b}");
                    assert_eq!(q.markers.iter().map(|m| &m.id).collect::<Vec<_>>(), p.markers.iter().map(|m| &m.id).collect::<Vec<_>>(), "标记先后");
                    assert_eq!(q.tracks[1], p.tracks[1], "锁着的轨");
                    let main_end = p.tracks[0].clips.last().map_or(0, |c| c.end());
                    assert_eq!(query::duration(q), f(main_end).max(5 * U), "总长 {lay:?} {a}–{b}");
                    assert_eq!(apply(q, &done.inverse).unwrap().project.to_json(), p.to_json(), "撤销");
                }
            }
        }
    }
    assert_eq!(cases, 2 * 233 * 28);
}

#[test]
fn cut_range_on_random_drafts_only_touches_the_cut() {
    let mut ran = 0;
    for seed in 0..2_000u64 {
        let mut r = Rng::new(0xC07_0000 + seed);
        let p = gen_project(&mut r);
        let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        let a = pick_time(&mut r, &clips).max(0);
        let b = a + if r.chance(50) { r.int(1, 3 * S) } else { r.int(1, 2_000) };
        let d = b - a;
        if p.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).any(|c| c.takes_speed() && !matches!(c.speed, Speed::Constant(s) if s >= 1.0)) {
            continue;
        }
        let done = apply(&p, &[Op::CutRange { start: a, end: b }]).unwrap_or_else(|e| panic!("种子 {seed}：拿掉 {a}–{b} 报错：{e}\n{}", brief(&p)));
        ran += 1;
        let q = &done.project;
        shape(q).unwrap_or_else(|e| panic!("种子 {seed}：{e}"));
        for t in &p.tracks {
            let now = q.tracks.iter().find(|x| x.id == t.id).unwrap();
            if t.locked {
                assert_eq!(now, t, "种子 {seed}：锁着的轨");
                continue;
            }
            for c in &t.clips {
                let got = now.clips.iter().find(|x| x.id == c.id);
                if c.end() <= a {
                    assert_eq!(got, Some(c), "种子 {seed}：{} 在 a 之前不该动", c.id);
                } else if c.start >= b {
                    let got = got.unwrap_or_else(|| panic!("种子 {seed}：{} 没了", c.id));
                    assert_eq!(Clip { transition: None, ..got.clone() }, Clip { start: c.start - d, transition: None, ..c.clone() }, "种子 {seed}：{} 只该往前挪", c.id);
                } else if c.start >= a && c.end() <= b {
                    assert!(got.is_none(), "种子 {seed}：{} 整个在里面该删掉", c.id);
                }
            }
        }
        let f = |x: Us| if x < a { x } else if x < b { a } else { x - d };
        assert_eq!(q.markers.iter().map(|m| (&m.id, m.at)).collect::<Vec<_>>(), p.markers.iter().map(|m| (&m.id, f(m.at))).collect::<Vec<_>>(), "种子 {seed}：标记");
    }
    assert!(ran > 800, "{ran}");
}

#[test]
fn cut_range_from_zero_works_on_slow_motion_too() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut c = Clip::new("c".into(), vid("a.mp4", Some(60 * S)), 0, 0, 800 * MS);
    c.speed = Speed::Constant(0.25);
    p.tracks[0].clips.push(c);
    let mut errs: Vec<String> = apply(&p, &[Op::CutRange { start: 0, end: 1 }]).err().map(|e| format!("最小反例：{e}")).into_iter().collect();
    for seed in 0..1_000u64 {
        let mut r = Rng::new(0xC08_0000 + seed);
        let p = magnet_main(&mut r, &[0.1, 0.25, 0.3, 0.5, 0.75], false);
        let b = r.int(1, p.tracks[0].clips[0].len().min(3 * S));
        if let Err(e) = apply(&p, &[Op::CutRange { start: 0, end: b }]) {
            errs.push(format!("种子 {seed}：拿掉 0–{b}：{e}"));
        }
    }
    assert!(errs.is_empty(), "{} 个反例，头一个：{}", errs.len(), errs[0]);
}


#[test]
fn split_anywhere_tiles_the_clip_exactly() {
    let speeds = [0.1, 0.25, 0.3, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 7.0, 10.0, 33.3, 100.0];
    let mut splits = 0u64;
    for &s in &speeds {
        let lens: Vec<Us> = (3..=40).chain((41..=400).step_by(13).filter(|_| s >= 1.0)).collect();
        for rev in [false, true] {
            for &n in &lens {
                let mut c = Clip::new("c".into(), vid("a.mp4", Some(10_000)), 7, 100, 100 + n);
                c.speed = Speed::Constant(s);
                c.reverse = rev;
                if c.len() < 2 {
                    continue;
                }
                let mut p = Project::new(1080, 1920, Fps::new(30, 1));
                p.settings.magnet = false;
                p.next_id = 100;
                p.tracks[0].clips.push(c.clone());
                for at in c.start + 1..c.end() {
                    splits += 1;
                    let ctx = format!("倍速 {s} 倒放 {rev} 素材 {n} 切在 {at}（片段 {}–{}）", c.start, c.end());
                    let done = apply(&p, &[Op::Split { clip: "c".into(), at }]).unwrap_or_else(|e| panic!("{ctx}：{e}"));
                    let [l, rt] = &done.project.tracks[0].clips[..] else { panic!("{ctx}：不是两段") };
                    assert_eq!((l.id.as_str(), &rt.id), ("c", &done.created[0]), "{ctx}");
                    assert_eq!((l.start, rt.end(), l.len() + rt.len()), (c.start, c.end(), c.len()), "{ctx}：两段拼不回原长");
                    assert_eq!(l.end(), rt.start, "{ctx}：中间有缝");
                    let gap = if rev {
                        assert_eq!((l.src_out, rt.src_in), (c.src_out, c.src_in), "{ctx}");
                        l.src_in - rt.src_out
                    } else {
                        assert_eq!((l.src_in, rt.src_out), (c.src_in, c.src_out), "{ctx}");
                        rt.src_in - l.src_out
                    };
                    assert!((gap.abs() as f64) < s.max(1.0), "{ctx}：素材接缝错开 {gap}");
                    let cut = l.end();
                    if s >= 1.0 {
                        assert_eq!(cut, at, "{ctx}：切点不准");
                    } else {
                        assert!((at - cut).abs() < 2 * (1.0 / s).ceil() as Us, "{ctx}：切点 {cut} 离 {at} 太远");
                    }
                }
            }
        }
    }
    println!("切了 {splits} 次");
    assert!(splits > 40_000, "{splits}");
}

#[test]
fn split_of_a_two_microsecond_clip_keeps_its_length() {
    let mut bad = Vec::new();
    for s in [0.3, 0.75] {
        let mut c = Clip::new("c".into(), vid("a.mp4", Some(10_000)), 7, 100, 102);
        c.speed = Speed::Constant(s);
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        p.tracks[0].clips.push(c.clone());
        for at in c.start + 1..c.end() {
            let q = apply(&p, &[Op::Split { clip: "c".into(), at }]).unwrap().project;
            let end = q.tracks[0].clips[1].end();
            if end != c.end() {
                bad.push(format!("{s} 倍、片段 {}–{}、切在 {at}：右段结尾 {end}", c.start, c.end()));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}


#[test]
fn trim_on_a_small_grid_matches_the_hand_rule() {
    const U: Us = 10 * MS;
    let frame = Fps::new(30, 1).frame_us();
    let mut cases = 0;
    for n in 1..=12 {
        let (start, src_in) = (10 * U, 5 * U);
        let len = n * U;
        let dur = src_in + len + 6 * U;
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.next_id = 100;
        let mut t = Track::new("tv".into(), TrackKind::Video);
        t.clips.push(Clip::new("c".into(), vid("a.mp4", Some(dur)), start, src_in, src_in + len));
        t.clips.push(Clip::new("b".into(), txt("x").clone().into_video(), 25 * U, 0, 5 * U));
        p.tracks.push(t);
        let p = tidy(p).unwrap();
        let end = start + len;
        for k in 0..=40 {
            for o in [-1, 0, 1] {
                let to = k * U + o;
                for edge in [Edge::Start, Edge::End] {
                    for ripple in [false, true] {
                        cases += 1;
                        let ctx = format!("长 {len} {edge:?} 到 {to} ripple {ripple}");
                        let res = apply(&p, &[Op::Trim { clip: "c".into(), edge, to, ripple }]);
                        let (new_start, new_end, ok) = match edge {
                            Edge::End => {
                                let delta = to - end;
                                let ok = if delta < 0 { to - start >= frame } else { delta <= dur - (src_in + len) && (ripple || to - 2 <= 25 * U) };
                                (start, to, ok)
                            }
                            Edge::Start => {
                                let delta = to - start;
                                let ok = if delta > 0 { end - to >= frame } else { to >= 0 && -delta <= src_in };
                                if ripple { (start, start + (end - to), ok) } else { (to, end, ok) }
                            }
                        };
                        let Ok(done) = res else {
                            assert!(!ok, "{ctx}：该成却报错 {}", res.unwrap_err());
                            continue;
                        };
                        assert!(ok, "{ctx}：该报错却成了");
                        let q = &done.project;
                        let c = find(q, "c").unwrap();
                        assert_eq!((c.start, c.end()), (new_start, new_end), "{ctx}");
                        match edge {
                            Edge::End => assert_eq!(c.src_in, src_in, "{ctx}"),
                            Edge::Start => assert_eq!((c.src_out, c.src_in), (src_in + len, src_in + len - (end - to)), "{ctx}"),
                        }
                        let b = find(q, "b").unwrap();
                        let want_b = if ripple { 25 * U + (new_end - new_start) - len } else { (25 * U).max(new_end) };
                        assert_eq!(b.start, want_b, "{ctx}：后面的");
                    }
                }
            }
        }
    }
    assert_eq!(cases, 12 * 41 * 3 * 4);
}

trait IntoVideo {
    fn into_video(self) -> Source;
}
impl IntoVideo for Source {
    fn into_video(self) -> Source {
        Source::Image { path: "x.png".into() }
    }
}


#[test]
fn riders_stay_on_their_moment_of_the_host() {
    let mut checked = 0;
    for seed in 0..2_000u64 {
        let mut r = Rng::new(0x41DE_0000 + seed);
        let mut p = magnet_main(&mut r, &[1.0, 1.0, 2.0, 0.5, 1.5, 3.0], false);
        p.tracks.push(Track::new("tx".into(), TrackKind::Text));
        let hosts: Vec<Clip> = p.tracks[0].clips.iter().filter(|c| c.len() > 10 * MS).cloned().collect();
        if hosts.is_empty() {
            continue;
        }
        let h = r.pick(&hosts);
        let s = r.int(h.start + 2 * MS, h.end() - 3 * MS);
        let rider = Clip::new("x".into(), txt("骑"), s, 0, r.int(MS, h.end() - MS - s).max(MS));
        let Ok(base) = apply(&p, &[Op::AddClip { track: "tx".into(), clip: rider }]) else { continue };
        let p = base.project;
        let m = h.moment_at(s);
        let main: Vec<&Clip> = p.tracks[0].clips.iter().collect();
        let other = |r: &mut Rng| main[r.idx(main.len())].id.clone();
        let op = match r.below(8) {
            0 => Op::Delete { clips: vec![other(&mut r)], ripple: false },
            1 => Op::Trim { clip: other(&mut r), edge: r.pick(&[Edge::Start, Edge::End]), to: pick_time(&mut r, &main), ripple: r.chance(50) },
            2 => Op::Move { clip: other(&mut r), start: pick_time(&mut r, &main).max(0), track: None },
            3 => Op::SetSpeed { clip: other(&mut r), speed: Speed::Constant(r.pick(&[0.5, 2.0, 1.0, 3.0])), ripple: false },
            4 => Op::InsertClip { track: "t1".into(), at: pick_time(&mut r, &main).max(0), clip: Clip::new(Id::default(), vid("b.mp4", Some(60 * S)), 0, 0, r.int(1, 30) * 100 * MS) },
            5 => Op::Freeze { clip: other(&mut r), at: pick_time(&mut r, &main), duration: r.int(1, 20) * 100 * MS, id: None },
            6 => Op::Split { clip: other(&mut r), at: pick_time(&mut r, &main) },
            _ => Op::Delete { clips: vec![h.id.clone()], ripple: false },
        };
        let Ok(done) = apply(&p, std::slice::from_ref(&op)) else { continue };
        checked += 1;
        let q = &done.project;
        let ctx = format!("种子 {seed}：{}\n{}", serde_json::to_string(&op).unwrap(), brief(&p));
        let x = find(q, "x");
        let pieces: Vec<&Clip> = std::iter::once(h.id.clone()).chain(done.created.iter().cloned()).filter_map(|id| find(q, id.as_str())).filter(|c| c.source == h.source).collect();
        if pieces.is_empty() {
            assert!(x.is_none(), "{ctx}\n主轨片段删了，骑在上面的文字该跟着删");
            continue;
        }
        let x = x.unwrap_or_else(|| panic!("{ctx}\n文字没了"));
        let slow = |c: &Clip| match c.speed { Speed::Constant(s) if s < 1.0 => (1.0 / s).ceil() as Us, _ => 1 };
        match pieces.iter().find_map(|c| c.time_of_moment(m).filter(|&t| t >= c.start && t < c.end() + MS).map(|t| (t, slow(c).max(slow(&h))))) {
            Some((t, tol)) => assert!((x.start - t).abs() <= tol, "{ctx}\n文字没跟上素材那一刻：在 {}，该在 {t}", x.start),
            None => assert_eq!(x.start, s, "{ctx}\n那一刻被裁掉了，文字该原地不动"),
        }
    }
    assert!(checked > 1_000, "{checked}");
}

#[test]
fn without_linkage_edits_off_the_main_track_leave_other_tracks_alone() {
    let mut checked = 0;
    for seed in 0..2_000u64 {
        let mut r = Rng::new(0x1150_0000 + seed);
        let mut p = gen_project(&mut r);
        p.settings.linkage = false;
        let Some(p) = tidy(p) else { continue };
        let clips: Vec<(usize, &Clip)> = p.tracks.iter().enumerate().filter(|(_, t)| !t.main).flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c))).collect();
        if clips.is_empty() {
            continue;
        }
        let (_, c) = clips[r.idx(clips.len())];
        let members: Vec<&Clip> = match &c.link {
            Some(l) => p.tracks.iter().flat_map(|t| &t.clips).filter(|x| x.link.as_ref() == Some(l)).collect(),
            None => vec![c],
        };
        let home: HashSet<&Id> = p.tracks.iter().filter(|t| t.clips.iter().any(|x| members.iter().any(|m| m.id == x.id))).map(|t| &t.id).collect();
        if p.tracks.iter().any(|t| t.main && home.contains(&t.id)) {
            continue;
        }
        let all: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        let op = match r.below(6) {
            0 => Op::Delete { clips: vec![c.id.clone()], ripple: r.chance(50) },
            1 => Op::Trim { clip: c.id.clone(), edge: r.pick(&[Edge::Start, Edge::End]), to: pick_time(&mut r, &all), ripple: r.chance(50) },
            2 => Op::Move { clip: c.id.clone(), start: pick_time(&mut r, &all).max(0), track: None },
            3 => Op::SetSpeed { clip: c.id.clone(), speed: Speed::Constant(r.pick(&[0.5, 2.0, 1.0])), ripple: r.chance(50) },
            4 => Op::Split { clip: c.id.clone(), at: pick_time(&mut r, &all) },
            _ => Op::Slip { clip: c.id.clone(), by: r.int(-S, S) },
        };
        let Ok(done) = apply(&p, std::slice::from_ref(&op)) else { continue };
        checked += 1;
        for t in p.tracks.iter().filter(|t| !home.contains(&t.id)) {
            let now = done.project.tracks.iter().find(|x| x.id == t.id).unwrap();
            assert_eq!(now, t, "种子 {seed}：{} 不该动\n{}\n{}", t.id, serde_json::to_string(&op).unwrap(), brief(&p));
        }
    }
    assert!(checked > 400, "{checked}");
}


fn two_keys_a_frame_apart(r: &mut Rng, speeds: &[f64]) -> Option<String> {
    let fps = r.pick(&[Fps::new(30, 1), Fps::new(25, 1), Fps::new(24, 1), Fps::new(30000, 1001), Fps::new(60, 1)]);
    let frame = fps.frame_us();
    let speed = r.pick(speeds);
    let mut p = Project::new(1080, 1920, fps);
    p.settings.magnet = false;
    let src_len = r.int(1, 40) * 250 * MS;
    let mut c = Clip::new("c".into(), vid("a.mp4", Some(600 * S)), r.int(0, 20) * 100 * MS, r.int(0, 100) * 100 * MS, 0);
    c.src_out = c.src_in + src_len;
    c.speed = Speed::Constant(speed);
    c.reverse = r.chance(20);
    if c.len() < 14 * frame {
        return None;
    }
    let k = r.int(1, 12);
    let t1 = c.start + r.int(0, c.len() - k * frame - 1);
    let t2 = t1 + k * frame;
    p.tracks[0].clips.push(c);
    let prop = r.pick(&PICTURE);
    let done = apply(&p, &[Op::SetKeyframe { clip: "c".into(), prop, at: t1, value: 1.0, ease: Ease::Linear }, Op::SetKeyframe { clip: "c".into(), prop, at: t2, value: 2.0, ease: Ease::Linear }]).ok()?;
    let n = find(&done.project, "c").unwrap().keyframes.get(&prop).map_or(0, Vec::len);
    (n != 2).then(|| format!("{:.2} 帧/秒、{speed} 倍速：在 {t1} 和 {t2}（隔 {k} 帧）各打一个 {prop:?} 关键帧，只剩 {n} 个", fps.as_f64()))
}

#[test]
fn keyframes_a_frame_apart_both_survive_at_normal_or_fast_speed() {
    for seed in 0..3_000u64 {
        let mut r = Rng::new(0x4E1_0000 + seed);
        if let Some(e) = two_keys_a_frame_apart(&mut r, &[1.0, 1.5, 2.0, 3.0, 10.0, 100.0]) {
            panic!("种子 {seed}：{e}");
        }
    }
}

#[test]
fn keyframes_a_frame_apart_both_survive_on_slow_motion() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut c = Clip::new("c".into(), vid("a.mp4", Some(60 * S)), 0, 0, S);
    c.speed = Speed::Constant(0.1);
    p.tracks[0].clips.push(c);
    let q = apply(&p, &[Op::SetKeyframe { clip: "c".into(), prop: Prop::X, at: 0, value: 1.0, ease: Ease::Linear }, Op::SetKeyframe { clip: "c".into(), prop: Prop::X, at: 33_333, value: 2.0, ease: Ease::Linear }]).unwrap().project;
    let mut errs = vec![];
    if q.tracks[0].clips[0].keyframes[&Prop::X].len() != 2 {
        errs.push(format!("最小反例：只剩 {:?}", q.tracks[0].clips[0].keyframes[&Prop::X]));
    }
    for seed in 0..3_000u64 {
        let mut r = Rng::new(0x4E2_0000 + seed);
        errs.extend(two_keys_a_frame_apart(&mut r, &[0.1, 0.25, 0.5, 0.75]).map(|e| format!("种子 {seed}：{e}")));
    }
    assert!(errs.is_empty(), "{} 个反例，头一个：{}", errs.len(), errs[0]);
}

#[test]
fn set_then_remove_keyframe_at_the_same_time_is_a_no_op() {
    for seed in 0..3_000u64 {
        let mut r = Rng::new(0x4E3_0000 + seed);
        let mut p = Project::new(1080, 1920, r.pick(&[Fps::new(30, 1), Fps::new(24, 1), Fps::new(30000, 1001)]));
        p.settings.magnet = false;
        let mut c = Clip::new("c".into(), vid("a.mp4", Some(600 * S)), r.int(0, 20) * 100 * MS, r.int(0, 100) * 100 * MS, 0);
        c.src_out = c.src_in + r.int(1, 40) * 250 * MS + r.int(0, 999);
        c.speed = gen_speed(&mut r);
        c.reverse = r.chance(20);
        if c.len() <= 0 {
            continue;
        }
        let at = c.start + r.int(0, c.len());
        p.tracks[0].clips.push(c);
        let prop = r.pick(&PICTURE);
        let set = |v: f64| Op::SetKeyframe { clip: "c".into(), prop, at, value: v, ease: Ease::Linear };
        let q = apply(&p, &[set(1.0), set(2.0)]).unwrap_or_else(|e| panic!("种子 {seed}：{e}")).project;
        let keys = &find(&q, "c").unwrap().keyframes[&prop];
        assert_eq!((keys.len(), keys[0].value), (1, 2.0), "种子 {seed}");
        let back = apply(&q, &[Op::RemoveKeyframe { clip: "c".into(), prop, at }]).unwrap_or_else(|e| panic!("种子 {seed}：删不掉：{e}")).project;
        assert_eq!(back, p, "种子 {seed}");
    }
}

#[test]
fn easing_stays_in_range_and_never_goes_back() {
    for ease in [Ease::Linear, Ease::EaseIn, Ease::EaseOut, Ease::EaseInOut, Ease::Hold] {
        let mut last = 0.0;
        for i in 0..=100_000 {
            let x = i as f64 / 100_000.0;
            let y = ease.apply(x);
            assert!((0.0..=1.0).contains(&y) && y >= last, "{ease:?} 在 {x}：{y}（前一个 {last}）");
            if ease == Ease::Hold {
                assert_eq!(y, 0.0);
            }
            last = y;
        }
        assert_eq!((ease.apply(0.0), ease.apply(1.0)), (0.0, if ease == Ease::Hold { 0.0 } else { 1.0 }), "{ease:?}");
    }
    let mut r = Rng::new(0xEA5E);
    for _ in 0..20_000 {
        let ease = r.pick(&[Ease::Linear, Ease::EaseIn, Ease::EaseOut, Ease::EaseInOut, Ease::Hold]);
        let at0 = 1_000 + r.int(1, 10 * S);
        let at = r.int(0, at0 + 1_000);
        for (prop, k) in [(Prop::X, -1.0), (Prop::Volume, 0.0)] {
            let (a, b) = (r.int(0, 400) as f64 / 40.0 + k * r.int(0, 400) as f64 / 4.0, r.int(0, 400) as f64 / 40.0 + k * r.int(0, 400) as f64 / 4.0);
            let keys = [Keyframe { at: 1_000, value: a, ease }, Keyframe { at: at0, value: b, ease: Ease::Linear }];
            let v = keyframe::sample(&keys, at, prop).unwrap();
            assert!(v >= a.min(b) - 1e-9 && v <= a.max(b) + 1e-9, "{prop:?} {ease:?} {a}→{b} 在 {at}：{v}");
        }
    }
}

#[test]
fn volume_is_never_negative() {
    let mut bad = Vec::new();
    for seed in 0..500u64 {
        let mut r = Rng::new(0x701_0000 + seed);
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.settings.magnet = false;
        p.tracks[0].clips.push(Clip::new("c".into(), vid("a.mp4", Some(60 * S)), 0, 0, 10 * S));
        let ops: Vec<Op> = (0..r.int(1, 3)).map(|_| Op::SetKeyframe { clip: "c".into(), prop: Prop::Volume, at: r.int(0, 10 * S), value: r.int(-8, 8) as f64 / 4.0, ease: Ease::Linear }).collect();
        let Ok(done) = apply(&p, &ops) else { continue };
        let c = &done.project.tracks[0].clips[0];
        if let Some(t) = (0..100).map(|k| k * S / 10).find(|&t| query::volume_at(c, t) < 0.0) {
            bad.push(format!("种子 {seed}：{t} 微秒音量 {}（关键帧 {:?}）", query::volume_at(c, t), c.keyframes[&Prop::Volume]));
        }
    }
    assert!(bad.is_empty(), "{} 个反例，头一个：{}", bad.len(), bad[0]);
}


#[test]
fn rotate_wraps_and_mirror_reverse_undo_themselves() {
    let mut r = Rng::new(0x2074);
    let base = {
        let mut p = Project::new(1080, 1920, Fps::new(30, 1));
        p.tracks[0].clips.push(Clip::new("c".into(), vid("a.mp4", Some(60 * S)), 0, 0, 5 * S));
        p
    };
    let mut p = base.clone();
    for i in 0..20_000 {
        let d = match r.below(6) {
            0 => r.pick(&[180.0, -180.0, 360.0, -360.0, 540.0, 0.0, -0.0, 179.999_999, 1e15, -1e300, f64::MAX, f64::MIN_POSITIVE]),
            1 => r.int(-3, 3) as f64 * 90.0,
            _ => (r.next() as i64 >> 20) as f64 / 1e3,
        };
        let old = p.tracks[0].clips[0].visual.transform.rotation;
        p = apply(&p, &[Op::Rotate { clip: "c".into(), degrees: d }]).unwrap().project;
        let now = p.tracks[0].clips[0].visual.transform.rotation;
        assert!(now.is_finite() && now > -180.0 && now <= 180.0, "第 {i} 次：{old} 转 {d} 得 {now}");
        if d.abs() < 1e9 {
            let k = (now - old - d) / 360.0;
            assert!((k - k.round()).abs() < 1e-6, "第 {i} 次：{old} 转 {d} 得 {now}");
        }
    }
    for seed in 0..1_500u64 {
        let mut r = Rng::new(0x3333_0000 + seed);
        let p = gen_project(&mut r);
        let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        if clips.is_empty() {
            continue;
        }
        let id = clips[r.idx(clips.len())].id.clone();
        let op = match r.below(3) {
            0 => Op::Mirror { clip: id, vertical: false },
            1 => Op::Mirror { clip: id, vertical: true },
            _ => Op::Reverse { clip: id },
        };
        if let Ok(done) = apply(&p, &[op.clone(), op.clone()]) {
            assert_eq!(done.project.to_json(), p.to_json(), "种子 {seed}：{op:?} 两次没回到原样");
        }
    }
}


#[test]
fn editor_matches_a_snapshot_model() {
    for seed in 0..300u64 {
        let mut r = Rng::new(0xED17_0000 + seed);
        let p0 = gen_project(&mut r);
        let mut ed = Editor::new(p0.clone());
        ed.limit = r.int(2, 8) as usize;
        let mut states = vec![p0];
        let mut labels: Vec<String> = vec![String::new()];
        let mut cur = 0usize;
        for step in 0..40 {
            let ctx = format!("种子 {seed} 第 {step} 下");
            match r.below(10) {
                0..=4 => {
                    let op = gen_op(&mut r, &ed.project);
                    let name = format!("步{step}");
                    let before = ed.project.clone();
                    match ed.apply(std::slice::from_ref(&op), name.clone()) {
                        Err(_) => assert_eq!(ed.project, before, "{ctx}：失败的操作改了草稿"),
                        Ok(_) if ed.project == before => {}
                        Ok(_) => {
                            states.truncate(cur + 1);
                            labels.truncate(cur + 1);
                            states.push(ed.project.clone());
                            labels.push(name);
                            cur += 1;
                            if cur > ed.limit {
                                states.remove(0);
                                labels.remove(0);
                                cur -= 1;
                            }
                        }
                    }
                }
                5 | 6 => {
                    let got = ed.undo().unwrap_or_else(|e| panic!("{ctx}：撤销失败 {e}"));
                    if cur > 0 {
                        assert_eq!(got.as_deref(), Some(labels[cur].as_str()), "{ctx}");
                        cur -= 1;
                    } else {
                        assert_eq!(got, None, "{ctx}");
                    }
                }
                7 | 8 => {
                    let got = ed.redo().unwrap_or_else(|e| panic!("{ctx}：重做失败 {e}"));
                    if cur + 1 < states.len() {
                        cur += 1;
                        assert_eq!(got.as_deref(), Some(labels[cur].as_str()), "{ctx}");
                    } else {
                        assert_eq!(got, None, "{ctx}");
                    }
                }
                _ => {
                    let from = r.int(0, cur as i64) as usize;
                    let merged = ed.squash(from, "并");
                    assert_eq!(merged, from + 1 < cur, "{ctx}：squash({from})，cur {cur}");
                    if merged {
                        states.drain(from + 1..cur);
                        labels.drain(from + 1..cur);
                        cur = from + 1;
                        labels[cur] = "并".into();
                    }
                }
            }
            assert_eq!(ed.project, states[cur], "{ctx}：草稿跟模型不一样");
            assert_eq!((ed.depth(), ed.can_undo(), ed.can_redo()), (cur, cur > 0, cur + 1 < states.len()), "{ctx}");
            assert_eq!(ed.undo_label(), (cur > 0).then(|| labels[cur].as_str()), "{ctx}");
        }
        let (first, last) = (states[0].clone(), states.last().unwrap().clone());
        while ed.undo().unwrap().is_some() {}
        assert_eq!(ed.project, first, "种子 {seed}：撤到头");
        while ed.redo().unwrap().is_some() {}
        assert_eq!(ed.project, last, "种子 {seed}：重做到头");
    }
}

#[test]
fn patch_diff_turns_any_draft_into_any_other() {
    for seed in 0..600u64 {
        let mut r = Rng::new(0xD1FF_0000 + seed);
        let a = gen_project(&mut r);
        let b = if r.chance(25) {
            gen_project(&mut r)
        } else {
            let mut b = a.clone();
            for _ in 0..r.int(0, 8) {
                if let Ok(d) = apply(&b, &[gen_op(&mut r, &b)]) {
                    b = d.project;
                }
            }
            b
        };
        for (x, y) in [(&a, &b), (&b, &a)] {
            let got = apply(x, &[Op::Patch(Patch::diff(x, y))]).unwrap_or_else(|e| panic!("种子 {seed}：{e}")).project;
            assert_eq!(got.to_json(), y.to_json(), "种子 {seed}");
        }
    }
}


#[test]
fn replace_source_keeps_the_clip_in_place() {
    for seed in 0..3_000u64 {
        let mut r = Rng::new(0x5EB_0000 + seed);
        let p = gen_project(&mut r);
        let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        if clips.is_empty() {
            continue;
        }
        let c = clips[r.idx(clips.len())];
        let source = match r.below(5) {
            0 => vid("n.mp4", Some(r.pick(&[S, 60 * S, 3600 * S]))),
            1 => Source::Image { path: "n.png".into() },
            2 => aud("n.mp3", Some(r.pick(&[S, 600 * S]))),
            3 => txt("新"),
            _ => vid("n.mp4", None),
        };
        if let Ok(done) = apply(&p, &[Op::ReplaceSource { clip: c.id.clone(), source }]) {
            let now = find(&done.project, c.id.as_str()).unwrap();
            assert_eq!((now.start, now.len()), (c.start, c.len()), "种子 {seed}：{}", c.id);
        }
    }
}

#[test]
fn replace_source_keeps_the_clip_in_place_even_if_a_still_carried_a_speed() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    let mut img = Clip::new("i".into(), Source::Image { path: "p.png".into() }, 0, 0, 4 * S);
    img.speed = Speed::Constant(2.0);
    p = apply(&p, &[Op::AddClip { track: "t1".into(), clip: img }]).expect("图片带倍速照样收下").project;
    let q = apply(&p, &[Op::ReplaceSource { clip: "i".into(), source: vid("v.mp4", Some(60 * S)) }]).unwrap().project;
    let c = &q.tracks[0].clips[0];
    assert_eq!((c.start, c.len()), (0, 4 * S), "换成视频以后变成了 {}", c.len());
}

#[test]
fn replace_source_keeps_picture_keyframes_in_place() {
    let mut p = Project::new(1080, 1920, Fps::new(30, 1));
    p.tracks[0].clips.push(Clip::new("c".into(), vid("a.mp4", Some(60 * S)), 0, 10 * S, 15 * S));
    let p = apply(&p, &[Op::SetKeyframe { clip: "c".into(), prop: Prop::X, at: 2 * S, value: 100.0, ease: Ease::Linear }]).unwrap().project;
    let mut errs = Vec::new();
    for source in [vid("b.mp4", Some(8 * S)), Source::Image { path: "p.png".into() }] {
        let q = apply(&p, &[Op::ReplaceSource { clip: "c".into(), source: source.clone() }]).unwrap().project;
        let c = &q.tracks[0].clips[0];
        let at = c.keyframes[&Prop::X][0].at;
        if c.time_of_moment(at) != Some(2 * S) {
            errs.push(format!("换成 {}：关键帧在素材 {at}，片段 {}–{}，时间线上在 {:?}（该在 2 秒）", source.label(), c.src_in, c.src_out, c.time_of_moment(at)));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

fn unreported(seeds: std::ops::Range<u64>, with_all: bool) -> HashMap<String, (u64, String)> {
    let mut misses = HashMap::new();
    for seed in seeds {
        let mut r = Rng::new(0xC4EA_0000 + seed);
        let p = gen_project(&mut r);
        let op = gen_op(&mut r, &p);
        if touches_timelines(&op) || matches!(op, Op::NestTimeline { .. }) {
            continue;
        }
        let Ok(done) = apply(&p, std::slice::from_ref(&op)) else { continue };
        let mut before: HashSet<String> = id_list(&p).into_iter().collect();
        before.extend(link_ids(&p));
        let q = &done.project;
        let mut new: Vec<String> = q.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.0.clone()).chain(q.markers.iter().map(|m| m.id.0.clone())).collect();
        if with_all {
            new.extend(q.tracks.iter().map(|t| t.id.0.clone()).chain(link_ids(q)));
        }
        for id in new {
            if !before.contains(&id) && !done.created.iter().any(|c| c.0 == id) {
                let kind = serde_json::to_value(&op).unwrap()["op"].as_str().unwrap().to_string();
                misses.entry(kind).or_insert((seed, id));
            }
        }
    }
    misses
}

#[test]
fn created_lists_every_new_clip_and_marker() {
    let misses = unreported(0..3_000, false);
    assert!(misses.is_empty(), "这些操作新起的片段 / 标记没报在 created 里（操作: (种子, id)）：{misses:?}");
}

#[test]
fn created_lists_every_new_track_and_group_too() {
    let misses = unreported(0..3_000, true);
    assert!(misses.is_empty(), "这些操作新起的 id 没报在 created 里（操作: (种子, id)）：{misses:?}");
}

#[test]
fn every_generated_op_round_trips_through_json() {
    for seed in 0..3_000u64 {
        let mut r = Rng::new(0x0750_0000 + seed);
        let p = gen_project(&mut r);
        for _ in 0..3 {
            let op = gen_op(&mut r, &p);
            let v = serde_json::to_value(&op).unwrap();
            let back: Op = serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("种子 {seed}：{v} 读不回来：{e}"));
            assert_eq!(back, op, "种子 {seed}：{v}");
        }
    }
}

#[test]
fn extreme_times_never_panic() {
    let big = [Us::MAX, Us::MIN, Us::MAX / 2, Us::MIN / 2, 1 << 62, -(1 << 62), Us::MAX - 1];
    let mut panics: HashMap<String, String> = HashMap::new();
    let mut wrong: HashMap<String, String> = HashMap::new();
    for seed in 0..1_500u64 {
        let mut r = Rng::new(0xE7_0000 + seed);
        let p = gen_project(&mut r);
        let clips: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        if clips.is_empty() {
            continue;
        }
        let c = clips[r.idx(clips.len())];
        let (id, t, x) = (c.id.clone(), p.tracks[0].id.clone(), r.pick(&big));
        let mut clip = c.clone();
        clip.id = Id::default();
        clip.start = x.max(0);
        let op = match r.below(12) {
            0 => Op::Trim { clip: id, edge: r.pick(&[Edge::Start, Edge::End]), to: x, ripple: r.chance(50) },
            1 => Op::Move { clip: id, start: x, track: None },
            2 => Op::Slip { clip: id, by: x },
            3 => Op::Split { clip: id, at: x },
            4 => Op::CutRange { start: r.pick(&[0, x]), end: x },
            5 => Op::Freeze { clip: id, at: c.start + 1, duration: x, id: None },
            6 => Op::AddClip { track: t, clip },
            7 => Op::InsertClip { track: t, at: x, clip },
            8 => Op::SetKeyframe { clip: id, prop: Prop::X, at: x, value: 1.0, ease: Ease::Linear },
            9 => Op::AddMarker { at: x, label: String::new(), id: None },
            10 => Op::Paste { track: t, at: x, clips: vec![c.clone()] },
            _ => Op::AddTransition { clip: id, kind: "dissolve".into(), duration: x },
        };
        let kind = serde_json::to_value(&op).unwrap()["op"].as_str().unwrap().to_string();
        let brief_op = serde_json::to_string(&op).unwrap().chars().take(200).collect::<String>();
        match try_apply(&p, std::slice::from_ref(&op)) {
            Err(msg) => {
                panics.entry(kind).or_insert(format!("种子 {seed}：{msg}：{brief_op}"));
            }
            Ok(Err(_)) => {}
            Ok(Ok(done)) => {
                let off_the_end = done.project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.start.checked_add(c.len()).is_none()).map(|c| format!("片段 {} 开头 {}、长 {}，结尾超出了能表示的时间", c.id, c.start, c.len()));
                let broken = off_the_end.or_else(|| catch_unwind(AssertUnwindSafe(|| check_step(&p, std::slice::from_ref(&op), &done))).unwrap_or(Err("检查结果时崩了".into())).err());
                if let Some(why) = broken {
                    wrong.entry(kind).or_insert(format!("种子 {seed}：收下了，但{why}：{brief_op}"));
                }
            }
        }
    }
    let list = |m: &HashMap<String, String>| m.values().cloned().collect::<Vec<_>>().join("\n");
    assert!(panics.is_empty() && wrong.is_empty(), "{} 种操作会崩：\n{}\n{} 种操作收下了却留下不正常的草稿：\n{}", panics.len(), list(&panics), wrong.len(), list(&wrong));
}


#[test]
fn make_then_break_compound_gives_every_clip_back() {
    let mut checked = 0;
    for seed in 0..1_500u64 {
        let mut r = Rng::new(0xC0C0_0000 + seed);
        let mut p = gen_project(&mut r);
        p.settings = EditSettings { magnet: false, linkage: false };
        let Some(p) = tidy(p) else { continue };
        let pool: Vec<&Clip> = p.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).collect();
        if pool.is_empty() {
            continue;
        }
        let mut ids: Vec<Id> = (0..r.int(1, 3)).map(|_| pool[r.idx(pool.len())].id.clone()).collect();
        ids.sort();
        ids.dedup();
        let Ok(made) = apply(&p, &[Op::MakeCompound { clips: ids.clone(), id: Some("k".into()) }]) else { continue };
        let back = apply(&made.project, &[Op::BreakCompound { clip: "k".into() }]).unwrap_or_else(|e| panic!("种子 {seed}：解不开：{e}"));
        checked += 1;
        for id in &ids {
            let (was, now) = (find(&p, id.as_str()).unwrap(), find(&back.project, id.as_str()).unwrap_or_else(|| panic!("种子 {seed}：{id} 没回来")));
            let strip = |c: &Clip| Clip { link: None, transition: None, ..c.clone() };
            assert_eq!(strip(now), strip(was), "种子 {seed}：{id} 回来变了\n{}", brief(&p));
        }
        shape(&back.project).unwrap_or_else(|e| panic!("种子 {seed}：{e}"));
    }
    assert!(checked > 300, "{checked}");
}

#[test]
fn duplicate_copies_are_exact_and_leave_the_originals_alone() {
    let mut checked = 0;
    for seed in 0..1_500u64 {
        let mut r = Rng::new(0xD0B1_0000 + seed);
        let mut p = gen_project(&mut r);
        p.settings = EditSettings { magnet: false, linkage: false };
        let Some(p) = tidy(p) else { continue };
        let pool: Vec<&Clip> = p.tracks.iter().flat_map(|t| &t.clips).collect();
        if pool.is_empty() {
            continue;
        }
        let pick = pool[r.idx(pool.len())];
        let group: Vec<&Clip> = match &pick.link {
            Some(l) => pool.iter().copied().filter(|c| c.link.as_ref() == Some(l)).collect(),
            None => vec![pick],
        };
        let Ok(done) = apply(&p, &[Op::Duplicate { clips: vec![pick.id.clone()] }]) else { continue };
        checked += 1;
        let q = &done.project;
        let mut copies: Vec<&Clip> = done.created.iter().filter_map(|id| find(q, id.as_str())).collect();
        assert_eq!(copies.len(), group.len(), "种子 {seed}");
        let end = group.iter().map(|c| c.end()).max().unwrap();
        let s0 = group.iter().map(|c| c.start).min().unwrap();
        let same = |c: &Clip| Clip { id: Id::default(), start: 0, link: None, transition: None, ..c.clone() };
        for orig in &group {
            let i = copies.iter().position(|c| same(c) == same(orig) && c.start - end == orig.start - s0);
            let i = i.unwrap_or_else(|| panic!("种子 {seed}：{} 没有一模一样、相对位置也对的副本\n{}", orig.id, brief(q)));
            copies.remove(i);
        }
        for c in &pool {
            assert_eq!(find(q, c.id.as_str()).map(|x| Clip { transition: None, ..x.clone() }), Some(Clip { transition: None, ..(*c).clone() }), "种子 {seed}：原来的 {} 动了", c.id);
        }
    }
    assert!(checked > 500, "{checked}");
}


#[test]
fn a_save_in_flight_is_not_clobbered_by_a_second_save() {
    use std::io::Write;
    let dir = scratch("clobber");
    let f = dir.join("a.yxproj");
    let mut r = Rng::new(7);
    let (mut a, mut b) = (gen_project(&mut r), gen_project(&mut r));
    (a.name, b.name) = ("甲".repeat(3_000), "乙".repeat(5_000));
    let old = gen_project(&mut r);
    old.save(&f).unwrap();
    let complete = |what: &str| -> Option<String> {
        match Project::load(&f) {
            Ok(p) if [&old, &a, &b].iter().any(|x| json_close(&serde_json::to_value(x).unwrap(), &serde_json::to_value(&p).unwrap())) => None,
            Ok(_) => Some(format!("{what}：读到的不是任何一份存过的草稿")),
            Err(e) => Some(format!("{what}：草稿读不出来了（{:?}：…{}）", e.code, e.message.chars().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect::<String>())),
        }
    };
    let tmp = f.with_extension("yxproj.tmp");
    let json = a.to_json();
    let half = json.len() / 2;
    let mut other = std::fs::File::create(&tmp).unwrap();
    other.write_all(&json.as_bytes()[..half]).unwrap();
    let mut bad: Vec<String> = Vec::new();
    bad.extend(b.save(&f).err().map(|e| format!("这边存盘报错：{e}")));
    bad.extend(complete("这边存完"));
    other.write_all(&json.as_bytes()[half..]).unwrap();
    other.sync_all().unwrap();
    bad.extend(complete("另一处写完后一半"));
    bad.extend(std::fs::rename(&tmp, &f).err().map(|e| format!("另一处存盘最后改名失败（它的临时文件被这边改名带走了）：{e}")));
    bad.extend(complete("两处都存完"));
    let left = listing(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(bad.is_empty() && left == ["a.yxproj".to_string()].into(), "{} 处不对（文件夹里剩 {left:?}）：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn concurrent_saves_never_expose_a_half_written_draft() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    const ROUNDS: usize = 60;
    let dir = scratch("race");
    let f = dir.join("a.yxproj");
    let mut r = Rng::new(7);
    let (mut a, mut b) = (gen_project(&mut r), gen_project(&mut r));
    (a.name, b.name) = ("A".repeat(300_000), "B".repeat(200_000));
    a.save(&f).unwrap();
    let (stop, torn) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let reader = {
        let (f, stop, torn) = (f.clone(), stop.clone(), torn.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if !Project::load(&f).is_ok_and(|p| p.name.len() == 300_000 && p.name.bytes().all(|c| c == b'A') || p.name.len() == 200_000 && p.name.bytes().all(|c| c == b'B')) {
                    torn.fetch_add(1, Ordering::Relaxed);
                }
            }
        })
    };
    let gate = Barrier::new(2);
    let (mut failed, mut broken, mut bad_rounds) = (0, 0, 0);
    for _ in 0..ROUNDS {
        let before = torn.load(Ordering::Relaxed);
        let save = |p: &Project| {
            gate.wait();
            p.save(&f).is_err()
        };
        let (x, y) = std::thread::scope(|s| {
            let (x, y) = (s.spawn(|| save(&a)), s.spawn(|| save(&b)));
            (x.join().unwrap(), y.join().unwrap())
        });
        let unreadable = !Project::load(&f).is_ok_and(|p| p == a || p == b);
        failed += usize::from(x) + usize::from(y);
        broken += usize::from(unreadable);
        bad_rounds += usize::from(x || y || unreadable || torn.load(Ordering::Relaxed) > before);
    }
    stop.store(true, Ordering::Relaxed);
    reader.join().unwrap();
    let left = listing(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!((bad_rounds, failed, broken, torn.load(Ordering::Relaxed)), (0, 0, 0, 0), "{ROUNDS} 轮里出事的轮数、存盘报错的次数、存完留下的不是完整一份的次数、读的线程读到不完整的次数；留下 {left:?}");
}
