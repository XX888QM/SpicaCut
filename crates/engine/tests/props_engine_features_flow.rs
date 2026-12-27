
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use yunxin_core::{Clip, Color, Id, Keyframe, Op, Prop, Reporter, Source, TrackKind, Us, SECOND};
use yunxin_engine::{Config, Session};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn int(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() % ((b - a) as u64 + 1)) as i64
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn real(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const SEED: u64 = 0x5EED_2026_1218;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yx-props-eff-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn bare() -> Config {
    Config { speech_dir: None, library_dir: None, face_model: None, separation_dir: None, matting_model: None, ..Config::from_env() }
}

fn session_with(name: &str, cfg: Config) -> (Session, PathBuf) {
    let d = temp(name);
    let mut s = Session::create(&d, name, cfg).unwrap();
    s.autosave = false;
    (s, d)
}

fn session(name: &str) -> (Session, PathBuf) {
    session_with(name, bare())
}

fn run(s: &mut Session, name: &str, input: Value) -> yunxin_engine::Reply {
    s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{name} {input}：{}", e.message))
}

fn main_track(s: &Session) -> Id {
    s.project().tracks.iter().find(|t| t.main).unwrap().id.clone()
}

fn find(s: &Session, id: &Id) -> Clip {
    yunxin_core::query::find_clip(s.project(), id).unwrap_or_else(|| panic!("眼前这条时间线上没有 {id}")).1.clone()
}

fn clip_ids(s: &Session) -> Vec<Id> {
    s.project().tracks.iter().flat_map(|t| &t.clips).map(|c| c.id.clone()).collect()
}

fn timeline_names(s: &Session) -> Vec<String> {
    s.project().timelines.iter().map(|t| t.name.clone()).collect()
}

fn active_name(s: &Session) -> String {
    let p = s.project();
    p.active_timeline().map_or("时间线01".into(), |i| p.timelines[i].name.clone())
}


#[derive(Clone, Debug, PartialEq)]
struct Line {
    volume: f64,
    keys: Vec<Keyframe>,
    fades: (Us, Us),
}

fn close(a: &Line, b: &Line) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0);
    near(a.volume, b.volume) && a.fades == b.fades && a.keys.len() == b.keys.len() && a.keys.iter().zip(&b.keys).all(|(x, y)| x.at == y.at && x.ease == y.ease && near(x.value, y.value))
}

#[allow(dead_code)]
fn survives_meta(l: &Line) -> bool {
    let back: Vec<Keyframe> = serde_json::from_value(serde_json::from_str(&json!(l.keys).to_string()).unwrap()).unwrap();
    let v: f64 = serde_json::from_str::<Value>(&json!(l.volume).to_string()).unwrap().as_f64().unwrap();
    back == l.keys && v == l.volume
}

fn line(c: &Clip) -> Line {
    Line { volume: c.audio.volume, keys: c.keyframes.get(&Prop::Volume).cloned().unwrap_or_default(), fades: (c.audio.fade_in, c.audio.fade_out) }
}

fn rest(c: &Clip) -> Value {
    let mut v = serde_json::to_value(c).unwrap();
    for k in ["volume", "fade_in", "fade_out"] {
        v["audio"].as_object_mut().map(|a| a.remove(k));
    }
    v["keyframes"].as_object_mut().map(|k| k.remove("volume"));
    if v["keyframes"].as_object().is_some_and(|k| k.is_empty()) {
        v["keyframes"] = Value::Null;
    }
    v
}

fn put_music(s: &mut Session, r: &mut Rng, n: usize) -> Id {
    let tid = Id::from(format!("bgm-{}-{n}", active_name(s)).as_str());
    let len = r.int(3, 20) * SECOND;
    let src_in = r.int(0, 10) * SECOND;
    let src = Source::Audio { path: format!("assets/bgm-music-{n}.wav"), duration: Some(60 * SECOND), stream: None };
    let mut c = Clip::new(Id::default(), src, r.int(0, 5) * SECOND, src_in, src_in + len);
    if r.chance(0.6) {
        c.audio.volume = (r.real(0.1, 2.0) * 100.0).round() / 100.0;
    }
    if r.chance(0.5) {
        let mut keys: Vec<Keyframe> = (0..r.int(1, 4)).map(|_| Keyframe { at: r.int(src_in, src_in + len), value: r.real(0.0, 2.0), ease: Default::default() }).collect();
        keys.sort_by_key(|k| k.at);
        keys.dedup_by_key(|k| k.at);
        c.keyframes.insert(Prop::Volume, keys);
    }
    if r.chance(0.5) {
        (c.audio.fade_in, c.audio.fade_out) = (r.int(0, len / 3), r.int(0, len / 3));
    }
    s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }, Op::AddClip { track: tid, clip: c }], "放配乐").unwrap()[1].clone()
}

#[derive(Clone, Debug)]
struct DuckRec {
    was: Line,
    made: Line,
    split: bool,
}

#[derive(Default)]
struct DuckModel {
    recs: BTreeMap<Id, DuckRec>,
    edited: Vec<Id>,
    family: BTreeMap<Id, Id>,
}

fn duck_off_checked(s: &mut Session, m: &mut DuckModel, only: &[Id], say: &str) {
    let before: Vec<Clip> = s.project().tracks.iter().flat_map(|t| &t.clips).cloned().collect();
    let targets: Vec<&Clip> = before.iter().filter(|c| if only.is_empty() { m.recs.contains_key(&c.id) } else { only.contains(&c.id) }).collect();
    let any = targets.iter().any(|c| m.recs.get(&c.id).is_some_and(|r| (line(c).volume, &line(c).keys) == (r.made.volume, &r.made.keys)));
    let got = s.run("yunxin.duck", &json!({ "off": true, "clips": only.iter().map(Id::as_str).collect::<Vec<_>>() }), &Reporter::silent());
    if std::env::var_os("PROPS_TRACE").is_some() {
        eprintln!("{say} 去掉 {only:?}：{:?}\n  模型 {:?}\n  账 {}", got.as_ref().map(|x| x.text()).map_err(|e| e.message.clone()), targets.iter().map(|c| (c.id.clone(), m.recs.get(&c.id).map(|r| (r.made.volume, r.made.keys.len(), line(c) == r.made)))).collect::<Vec<_>>(), s.project().meta.get("duck").cloned().unwrap_or_default().chars().take(600).collect::<String>());
    }
    if !any {
        assert!(targets.iter().any(|c| m.recs.contains_key(&c.id)) || got.is_err(), "{say}：没变小过的去掉应该报错：{:?}", got.map(|x| x.text()));
        assert_eq!(s.project().tracks.iter().flat_map(|t| &t.clips).cloned().collect::<Vec<_>>(), before, "{say}：没有能还原的，草稿不该变");
        return;
    }
    let got = got.unwrap_or_else(|e| panic!("{say}：去掉失败：{}", e.message));
    for c in &before {
        let now = find(s, &c.id);
        assert_eq!(rest(&now), rest(c), "{say}：去掉配乐自动变小动了 {} 别的东西", c.id);
        let target = targets.iter().any(|t| t.id == c.id);
        match m.recs.get(&c.id).cloned().filter(|_| target) {
            Some(r) if (line(c).volume, &line(c).keys) == (r.made.volume, &r.made.keys) => {
                let fades = if r.split { line(&now).fades } else if line(c).fades == r.made.fades { r.was.fades } else { line(c).fades };
                let want = Line { fades, ..r.was.clone() };
                assert!(close(&line(&now), &want), "{say}：{} 没还原到变小前（{}）：{:?} / {want:?}", c.id, got.text(), line(&now));
                m.recs.remove(&c.id);
            }
            _ => assert_eq!(line(&now), line(c), "{say}：{} 不该动（手改过或没变小过）", c.id),
        }
    }
}

#[test]
fn 配乐自动变小_切开换时间线复制以后_去掉都还原到变小前_手改的不动() {
    let mut r = Rng::new(SEED ^ 30);
    for case in 0..60 {
        let (mut s, dir) = session(&format!("duck-{case}"));
        let mut m = DuckModel::default();
        let mut n = 0;
        for _ in 0..r.int(1, 3) {
            n += 1;
            let id = put_music(&mut s, &mut r, n);
            m.family.insert(id.clone(), id);
        }
        let ops = r.int(3, 14);
        for step in 0..ops {
            let say = format!("种子 {} 第 {case} 组第 {step} 步", SEED ^ 30);
            let ids: Vec<Id> = clip_ids(&s);
            if std::env::var_os("PROPS_TRACE").is_some() {
                eprintln!("{say} 在 {}，片段 {:?}", active_name(&s), ids.iter().map(|i| (i.clone(), line(&find(&s, i)), m.recs.get(i).map(|r| r.made.clone()))).collect::<Vec<_>>());
            }
            match r.below(10) {
                0..=2 => {
                    let clean: Vec<Id> = ids.iter().filter(|i| !m.edited.contains(i)).cloned().collect();
                    let all = clean.len() == ids.len() && r.chance(0.5);
                    let pick: Vec<Id> = if all { vec![] } else { clean.iter().filter(|_| r.chance(0.6)).cloned().collect() };
                    if !all && pick.is_empty() {
                        continue;
                    }
                    let speak = r.int(-60, 0) as f64;
                    let between = r.int(speak as i64, 0) as f64;
                    let ducked: Vec<Id> = if all { ids.clone() } else { pick.clone() };
                    let was: Vec<Line> = ducked.iter().map(|i| line(&find(&s, i))).collect();
                    run(&mut s, "yunxin.duck", json!({ "clips": pick.iter().map(Id::as_str).collect::<Vec<_>>(), "speak": speak, "between": between }));
                    for (i, w) in ducked.iter().zip(was) {
                        let made = line(&find(&s, i));
                        assert_eq!(made.volume, 1.0, "{say}：变小写成音量线，音量是 1");
                        let (was, split) = m.recs.get(i).map_or((w, false), |o| (o.was.clone(), o.split));
                        m.recs.insert(i.clone(), DuckRec { was, made, split });
                    }
                }
                3 => {
                    let i = r.pick(&ids).clone();
                    let c = find(&s, &i);
                    if c.len() < 2 * SECOND {
                        continue;
                    }
                    let at = c.start + r.int(SECOND / 2, c.len() - SECOND / 2);
                    let right = s.apply(&[Op::Split { clip: i.clone(), at }], "切开").unwrap()[0].clone();
                    m.family.insert(right.clone(), m.family[&i].clone());
                    if let Some(mut rec) = m.recs.get(&i).cloned() {
                        rec.split = true;
                        m.recs.insert(right.clone(), rec.clone());
                        m.recs.insert(i.clone(), rec);
                    }
                    if m.edited.contains(&i) {
                        m.edited.push(right);
                    }
                }
                4 => {
                    let i = r.pick(&ids).clone();
                    let c = find(&s, &i);
                    let op = if r.chance(0.5) {
                        Op::Set { clip: i.clone(), path: "/audio/volume".into(), value: json!((r.real(0.1, 2.0) * 100.0).round() / 100.0) }
                    } else {
                        Op::Set { clip: i.clone(), path: "/keyframes/volume".into(), value: json!([{ "at": c.src_in, "value": r.real(0.0, 2.0) }]) }
                    };
                    s.apply(&[op], "手改音量").unwrap();
                    m.edited.push(i);
                }
                5 | 6 => {
                    let only: Vec<Id> = if r.chance(0.6) { vec![] } else { ids.iter().filter(|_| r.chance(0.5)).cloned().collect() };
                    if !only.is_empty() || r.chance(0.8) {
                        duck_off_checked(&mut s, &mut m, &only, &say);
                    }
                }
                7 if s.project().timelines.len() < 4 => {
                    run(&mut s, "yunxin.timeline-new", json!({}));
                    for _ in 0..r.int(1, 2) {
                        n += 1;
                        let id = put_music(&mut s, &mut r, n);
                        m.family.insert(id.clone(), id);
                    }
                }
                8 if s.project().timelines.len() < 4 => {
                    let old = clip_ids(&s);
                    run(&mut s, "yunxin.timeline-copy", json!({}));
                    for (a, b) in old.iter().zip(clip_ids(&s)) {
                        m.family.insert(b.clone(), m.family[a].clone());
                        if let Some(rec) = m.recs.get(a).cloned() {
                            m.recs.insert(b.clone(), rec);
                        }
                        if m.edited.contains(a) {
                            m.edited.push(b);
                        }
                    }
                }
                _ => {
                    let names = timeline_names(&s);
                    if names.len() > 1 {
                        run(&mut s, "yunxin.timeline-switch", json!({ "timeline": r.pick(&names) }));
                    }
                }
            }
        }
        for name in timeline_names(&s) {
            run(&mut s, "yunxin.timeline-switch", json!({ "timeline": name }));
            duck_off_checked(&mut s, &mut m, &[], &format!("种子 {} 第 {case} 组收尾（{name}）", SEED ^ 30));
        }
        if s.project().timelines.is_empty() {
            duck_off_checked(&mut s, &mut m, &[], &format!("种子 {} 第 {case} 组收尾", SEED ^ 30));
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn 配乐自动变小_切开后两半一起再变小_去掉两半都回到原样() {
    let mut r = Rng::new(SEED ^ 33);
    for case in 0..10 {
        let (mut s, dir) = session(&format!("duck-split-{case}"));
        let id = put_music(&mut s, &mut r, 1);
        let c = find(&s, &id);
        let before = line(&c);
        run(&mut s, "yunxin.duck", json!({}));
        let right = s.apply(&[Op::Split { clip: id.clone(), at: c.start + c.len() / 2 }], "切开").unwrap()[0].clone();
        run(&mut s, "yunxin.duck", json!({ "speak": -20, "between": -8 }));
        run(&mut s, "yunxin.duck", json!({ "off": true }));
        for half in [&id, &right] {
            let now = line(&find(&s, half));
            assert!(close(&Line { fades: before.fades, ..now.clone() }, &before), "种子 {} 第 {case} 组：{half} 没回到变小前：{now:?} / {before:?}", SEED ^ 33);
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn 配乐自动变小_复制时间线后原来那条再变小_副本去掉也还原() {
    let mut r = Rng::new(SEED ^ 34);
    for case in 0..10 {
        let (mut s, dir) = session(&format!("duck-copy-{case}"));
        let id = put_music(&mut s, &mut r, 1);
        let before = line(&find(&s, &id));
        run(&mut s, "yunxin.duck", json!({}));
        run(&mut s, "yunxin.timeline-copy", json!({ "name": "副本" }));
        run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "时间线01" }));
        run(&mut s, "yunxin.duck", json!({ "speak": -24, "between": -12 }));
        run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "副本" }));
        let got = s.run("yunxin.duck", &json!({ "off": true }), &Reporter::silent());
        let copy = clip_ids(&s)[0].clone();
        let now = line(&find(&s, &copy));
        assert!(close(&now, &before), "种子 {} 第 {case} 组：副本 {copy} 没还原（{:?}）：{now:?} / {before:?}", SEED ^ 34, got.map(|x| x.text()).map_err(|e| e.message));
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn 配乐自动变小_同素材同线切分及复制仍分别还原() {
    let (mut s, dir) = session("duck-same-source");
    let mut ids = Vec::new();
    for (track, volume) in [("bed-a", 0.3), ("bed-b", 0.8)] {
        let track = Id::from(track);
        let src = Source::Audio { path: "assets/same-music.wav".into(), duration: Some(8 * SECOND), stream: None };
        let mut clip = Clip::new(Id::default(), src, 0, 0, 8 * SECOND);
        clip.audio.volume = volume;
        let ops = [Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(track.clone()) }, Op::AddClip { track, clip }];
        ids.push(s.apply(&ops, "放配乐").unwrap()[1].clone());
    }
    run(&mut s, "yunxin.duck", json!({ "clips": ids }));
    assert_eq!(line(&find(&s, &ids[0])), line(&find(&s, &ids[1])));
    for split in [false, true] {
        let depth = s.editor.depth();
        let clip = Clip::new(Id::default(), Source::Solid { color: Color([0, 0, 0, 255]) }, 0, 0, 8 * SECOND);
        let v = s.apply(&[Op::AddClip { track: main_track(&s), clip }], "放画面").unwrap()[0].clone();
        let clips = vec![v, ids[0].clone(), ids[1].clone()];
        let group = s.apply(&[Op::MakeCompound { clips, id: None }], "复合").unwrap()[0].clone();
        let op = if split { Op::Split { clip: group, at: 4 * SECOND } } else { Op::Duplicate { clips: vec![group] } };
        let copy = s.apply(&[op], "新复合片段").unwrap()[0].clone();
        let Source::Compound { tracks } = find(&s, &copy).source else { unreachable!() };
        let inner: Vec<Id> = tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
        s.apply(&[Op::BreakCompound { clip: copy }], "解开").unwrap();
        s.duck_off(&inner).unwrap();
        assert_eq!(inner.iter().map(|id| find(&s, id).audio.volume).collect::<Vec<_>>(), [0.3, 0.8]);
        while s.editor.depth() > depth {
            s.undo().unwrap();
        }
    }
    let unsplit = s.project().clone();
    let right = s.apply(&[Op::Split { clip: ids[1].clone(), at: 4 * SECOND }], "切开").unwrap()[0].clone();
    s.undo().unwrap();
    assert_eq!(s.project(), &unsplit);
    s.redo().unwrap();
    s.apply(&[Op::SetProject { path: "/meta/duck".into(), value: json!(unsplit.meta["duck"]) }], "旧记录").unwrap();
    let old = s.project().clone();
    assert!(s.duck_off(std::slice::from_ref(&right)).unwrap_err().message.contains("无法确定原音量"));
    assert_eq!(s.project(), &old);
    s.undo().unwrap();
    let duplicated = s.apply(&[Op::Duplicate { clips: vec![right.clone()] }], "复制片段").unwrap()[0].clone();
    s.duck_off(std::slice::from_ref(&duplicated)).unwrap();
    assert_eq!(find(&s, &duplicated).audio.volume, 0.8);
    s.undo().unwrap();
    s.undo().unwrap();
    run(&mut s, "yunxin.timeline-copy", json!({ "name": "副本" }));
    let copy = clip_ids(&s);
    run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "时间线01" }));
    run(&mut s, "yunxin.duck", json!({ "clips": [ids[0]], "between": -8 }));
    s.save().unwrap();
    drop(s);
    let mut s = Session::open(&dir, bare()).unwrap();
    run(&mut s, "yunxin.duck", json!({ "off": true }));
    assert_eq!(find(&s, &right).audio.volume, 0.8);
    assert_eq!(find(&s, &ids[0]).audio.volume, 0.3);
    assert_eq!(find(&s, &ids[1]).audio.volume, 0.8);
    run(&mut s, "yunxin.timeline-switch", json!({ "timeline": "副本" }));
    run(&mut s, "yunxin.duck", json!({ "off": true }));
    assert_eq!(copy.iter().map(|id| find(&s, id).audio.volume).collect::<Vec<_>>(), [0.3, 0.8, 0.8]);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 配乐自动变小_手改以后再变小_去掉回到手改的那条() {
    let mut r = Rng::new(SEED ^ 31);
    for case in 0..10 {
        let (mut s, dir) = session(&format!("duck-edit-{case}"));
        let id = put_music(&mut s, &mut r, 1);
        run(&mut s, "yunxin.duck", json!({}));
        let mine = (r.real(0.1, 2.0) * 100.0).round() / 100.0;
        s.apply(&[Op::Set { clip: id.clone(), path: "/audio/volume".into(), value: json!(mine) }, Op::Set { clip: id.clone(), path: "/keyframes/volume".into(), value: json!([]) }], "手改音量").unwrap();
        let edited = line(&find(&s, &id));
        run(&mut s, "yunxin.duck", json!({}));
        run(&mut s, "yunxin.duck", json!({ "off": true }));
        let now = line(&find(&s, &id));
        assert_eq!((now.volume, now.keys), (edited.volume, edited.keys), "种子 {} 第 {case} 组：手改成音量 {mine} 以后再变小、再去掉，没回到手改的那条", SEED ^ 31);
        let mut expected = line(&find(&s, &id));
        run(&mut s, "yunxin.duck", json!({}));
        s.apply(&[Op::Set { clip: id.clone(), path: "/audio/fade_in".into(), value: json!(123_456) }], "手改淡入").unwrap();
        expected.fades = line(&find(&s, &id)).fades;
        run(&mut s, "yunxin.duck", json!({ "between": -8 }));
        run(&mut s, "yunxin.duck", json!({ "off": true }));
        assert_eq!(line(&find(&s, &id)), expected);
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}


#[test]
fn 配乐自动变小_变小完马上去掉_一定还原_不会误说手改过() {
    let mut r = Rng::new(SEED ^ 32);
    for case in 0..60 {
        let (mut s, dir) = session(&format!("duck-now-{case}"));
        let id = put_music(&mut s, &mut r, 1);
        let before = line(&find(&s, &id));
        let speak = r.int(-60, 0) as f64;
        let between = r.int(speak as i64, 0) as f64;
        run(&mut s, "yunxin.duck", json!({ "speak": speak, "between": between }));
        let got = run(&mut s, "yunxin.duck", json!({ "off": true }));
        let say = format!("种子 {} 第 {case} 组（speak {speak}、between {between}，原来 {before:?}）", SEED ^ 32);
        assert!(!got.text().contains("又改过"), "{say}：{}", got.text());
        assert_eq!(line(&find(&s, &id)), before, "{say}：没逐字节还原");
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}


const PULSE_PROPS: [Prop; 5] = [Prop::ScaleX, Prop::ScaleY, Prop::Exposure, Prop::Brightness, Prop::Blur];

fn beat_stage(ss: [&mut Session; 2], r: &mut Rng) {
    let n = r.int(1, 3);
    let mut clips = Vec::new();
    let mut at = 0;
    for _ in 0..n {
        let len = r.int(2_000, 8_000) * 1_000;
        let rgb = *r.pick(&[[200u8, 30, 30], [30, 30, 200], [30, 160, 30]]);
        clips.push(Clip::new(Id::default(), Source::Solid { color: Color([rgb[0], rgb[1], rgb[2], 255]) }, at, 0, len));
        at += len;
    }
    let period = r.int(300, 800) * 1_000;
    let first = r.int(100, 500) * 1_000;
    let marks: Vec<Us> = (0..).map(|k| first + k * period).take_while(|t| *t < at).collect();
    for s in ss {
        let main = main_track(s);
        let tid = Id::from(format!("bgm-{}", s.project().next_id).as_str());
        let mut ops: Vec<Op> = clips.iter().map(|c| Op::AddClip { track: main.clone(), clip: c.clone() }).collect();
        ops.push(Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) });
        ops.push(Op::AddClip { track: tid, clip: Clip::new(Id::default(), Source::Audio { path: "assets/bgm-music.wav".into(), duration: Some(120 * SECOND), stream: None }, 0, 0, at) });
        ops.extend(marks.iter().map(|&t| Op::AddMarker { at: t, label: "节拍".into(), id: None }));
        s.apply(&ops, "料").unwrap();
    }
}

fn keys_by_place(s: &Session) -> Vec<BTreeMap<Prop, Vec<Keyframe>>> {
    s.project().tracks.iter().flat_map(|t| &t.clips).map(|c| c.keyframes.clone()).collect()
}

fn non_pulse(k: &BTreeMap<Prop, Vec<Keyframe>>) -> BTreeMap<Prop, Vec<Keyframe>> {
    k.iter().filter(|(p, v)| !PULSE_PROPS.contains(p) && !v.is_empty()).map(|(p, v)| (*p, v.clone())).collect()
}

fn same_on_both(real: &mut Session, shadow: &mut Session, f: impl Fn(&mut Session) -> Option<Vec<Id>>) -> Option<(Vec<Id>, Vec<Id>)> {
    let a = f(real)?;
    let b = f(shadow)?;
    Some((a, b))
}

#[test]
fn 卡点特效_切开换时间线复制以后_去掉去得干净_自己打的不动_再加是换掉() {
    let mut r = Rng::new(SEED ^ 40);
    let mut steps = 0;
    for case in 0..25 {
        let (mut real, d1) = session(&format!("fx-{case}"));
        let (mut shadow, d2) = session(&format!("fx-shadow-{case}"));
        beat_stage([&mut real, &mut shadow], &mut r);
        for step in 0..r.int(3, 12) {
            let say = format!("种子 {} 第 {case} 组第 {step} 步", SEED ^ 40);
            let main: Vec<Id> = real.project().tracks.iter().filter(|t| t.main).flat_map(|t| &t.clips).map(|c| c.id.clone()).collect();
            match r.below(9) {
                0..=2 => {
                    let fx = *r.pick(&["zoom", "white", "black", "blur"]);
                    let mut input = json!({ "fx": fx });
                    if r.chance(0.7) {
                        input["every"] = json!(*r.pick(&[1, 2, 4, 8]));
                    }
                    if r.chance(0.4) {
                        input["clips"] = json!(main.iter().filter(|_| r.chance(0.6)).map(Id::as_str).collect::<Vec<_>>());
                    }
                    let before = serde_json::to_string(real.project()).unwrap();
                    match real.run("yunxin.beat-fx", &input, &Reporter::silent()) {
                        Ok(_) => {
                            let once = keys_by_place(&real);
                            real.run("yunxin.beat-fx", &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{say}：同样的再加一遍失败：{}", e.message));
                            assert_eq!(keys_by_place(&real), once, "{say}：{input} 再加一遍关键帧变了（叠了一层）");
                        }
                        Err(_) => assert_eq!(serde_json::to_string(real.project()).unwrap(), before, "{say}：{input} 报错了草稿却变了"),
                    }
                }
                3 => {
                    let i = r.below(main.len());
                    let c = find(&real, &main[i]);
                    if c.len() < 400_000 {
                        continue;
                    }
                    let at = c.start + r.int(200_000, c.len() - 200_000);
                    same_on_both(&mut real, &mut shadow, |s| {
                        let id = s.project().tracks.iter().find(|t| t.main).unwrap().clips[i].id.clone();
                        Some(s.apply(&[Op::Split { clip: id, at }], "切开").unwrap())
                    });
                }
                4 => {
                    let i = r.below(main.len());
                    let prop = *r.pick(&[Prop::Opacity, Prop::Rotation, Prop::ScaleX, Prop::Brightness]);
                    let c = find(&real, &main[i]);
                    let k = Keyframe { at: r.int(c.src_in, c.src_out - 1), value: (r.real(0.0, 2.0) * 1e4).round() / 1e4 + 1e-5, ease: Default::default() };
                    for s in [&mut real, &mut shadow] {
                        let c = s.project().tracks.iter().find(|t| t.main).unwrap().clips[i].clone();
                        let mut keys = c.keyframes.get(&prop).cloned().unwrap_or_default();
                        keys.retain(|x| x.at != k.at);
                        keys.push(k.clone());
                        keys.sort_by_key(|x| x.at);
                        let path = format!("/keyframes/{}", serde_json::to_value(prop).unwrap().as_str().unwrap());
                        s.apply(&[Op::Set { clip: c.id.clone(), path, value: json!(keys) }], "手打关键帧").unwrap();
                    }
                }
                5 => {
                    let mut input = json!({ "off": true });
                    if r.chance(0.5) {
                        input["fx"] = json!(*r.pick(&["zoom", "white", "black", "blur"]));
                    } else {
                        input["clips"] = json!(main.iter().filter(|_| r.chance(0.5)).map(Id::as_str).collect::<Vec<_>>());
                    }
                    let _ = real.run("yunxin.beat-fx", &input, &Reporter::silent());
                }
                6 if real.project().timelines.len() < 4 => {
                    for s in [&mut real, &mut shadow] {
                        run(s, "yunxin.timeline-new", json!({}));
                    }
                    beat_stage([&mut real, &mut shadow], &mut r);
                }
                7 if real.project().timelines.len() < 4 => {
                    for s in [&mut real, &mut shadow] {
                        run(s, "yunxin.timeline-copy", json!({}));
                    }
                }
                _ => {
                    let names = timeline_names(&real);
                    if names.len() > 1 {
                        let name = r.pick(&names).clone();
                        for s in [&mut real, &mut shadow] {
                            run(s, "yunxin.timeline-switch", json!({ "timeline": name }));
                        }
                    }
                }
            }
            let (a, b) = (keys_by_place(&real), keys_by_place(&shadow));
            assert_eq!(a.iter().map(non_pulse).collect::<Vec<_>>(), b.iter().map(non_pulse).collect::<Vec<_>>(), "{say}：卡点不碰的属性跟对照草稿不一样了");
            steps += 1;
        }
        let names = timeline_names(&real);
        for name in if names.is_empty() { vec![String::new()] } else { names } {
            if !name.is_empty() {
                for s in [&mut real, &mut shadow] {
                    run(s, "yunxin.timeline-switch", json!({ "timeline": name }));
                }
            }
            let _ = real.run("yunxin.beat-fx", &json!({ "off": true }), &Reporter::silent());
            assert_eq!(keys_by_place(&real), keys_by_place(&shadow), "种子 {} 第 {case} 组收尾（{name}）：全去掉以后跟从没加过的不一样", SEED ^ 40);
        }
        drop((real, shadow));
        std::fs::remove_dir_all(&d1).unwrap();
        std::fs::remove_dir_all(&d2).unwrap();
    }
    eprintln!("卡点特效 {steps} 步");
}

#[test]
fn 卡点特效_同一种再加_记账不越记越多() {
    let mut r = Rng::new(SEED ^ 41);
    for case in 0..20 {
        let (mut s, d) = session(&format!("fx-meta-{case}"));
        let (mut t, d2) = session(&format!("fx-meta-shadow-{case}"));
        beat_stage([&mut s, &mut t], &mut r);
        let input = json!({ "fx": *r.pick(&["zoom", "white", "black", "blur"]), "every": *r.pick(&[1, 2, 4]) });
        let count = |s: &Session| serde_json::from_str::<Value>(s.project().meta.get("beat_fx").map_or("{}", |x| x.as_str())).unwrap()["keys"].as_array().map_or(0, Vec::len);
        if s.run("yunxin.beat-fx", &input, &Reporter::silent()).is_err() {
            continue;
        }
        let once = count(&s);
        for k in 2..=4 {
            run(&mut s, "yunxin.beat-fx", input.clone());
            assert_eq!(count(&s), once, "种子 {} 第 {case} 组：{input} 加第 {k} 次，记账从 {once} 条变成 {} 条", SEED ^ 41, count(&s));
        }
        drop((s, t));
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_dir_all(&d2).unwrap();
    }
}



fn shown(c: &Clip, (sw, sh): (f64, f64), (w, h): (f64, f64), (ax, ay): (f64, f64), cover_fill: bool) -> ([f64; 4], (f64, f64)) {
    let t = &c.visual.transform;
    let fit = if cover_fill { (w / sw).max(h / sh) } else { (w / sw).min(h / sh) };
    let (bw, bh) = (sw * fit * t.scale_x, sh * fit * t.scale_y);
    let (left, top) = (w / 2.0 + t.x - bw / 2.0, h / 2.0 + t.y - bh / 2.0);
    let k = &c.visual.crop;
    let (l, r) = if t.flip_h { (k.right, k.left) } else { (k.left, k.right) };
    let (tp, b) = if t.flip_v { (k.bottom, k.top) } else { (k.top, k.bottom) };
    let (dx, dy) = (if t.flip_h { 1.0 - ax } else { ax }, if t.flip_v { 1.0 - ay } else { ay });
    ([left + l * bw, top + tp * bh, left + (1.0 - r) * bw, top + (1.0 - b) * bh], (left + dx * bw, top + dy * bh))
}

fn face_plan(len: Us, b: [f64; 4]) -> yunxin_core::FaceMask {
    let n = (len * 30 / SECOND + 2) as usize;
    serde_json::from_value(json!({ "from": 0, "fps": 30.0, "cell": 0.05, "frames": vec![vec![json!({ "x": b[0], "y": b[1], "w": b[2], "h": b[3], "oval": true })]; n], "ok": true })).unwrap()
}

fn layout_of(s: &Session, c: &Clip) -> Value {
    let track = s.project().tracks.iter().find(|t| t.clips.iter().any(|x| x.id == c.id)).unwrap().id.clone();
    let t = &c.visual.transform;
    let keys: BTreeMap<String, Value> = c.keyframes.iter().filter(|(_, v)| !v.is_empty()).map(|(p, v)| (format!("{p:?}"), json!(v))).collect();
    json!({ "track": track, "start": c.start, "rect": [t.x, t.y, t.scale_x, t.scale_y], "flip": [t.flip_h, t.flip_v], "crop": c.visual.crop, "corner": c.visual.corner_radius, "keys": keys })
}

fn near_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0)
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| near_json(a, b)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| near_json(v, w))),
        _ => a == b,
    }
}

#[test]
fn 分屏真跑_按打码记下的脸取景_脸在格子正中_去掉回到原样() {
    let mut r = Rng::new(SEED ^ 60);
    let mut cells_checked = 0;
    for case in 0..40 {
        let (mut s, dir) = session(&format!("split-{case}"));
        let (w, h) = match r.below(4) {
            0 => (1080, 1920),
            1 => (1920, 1080),
            2 => (1080, 1080),
            _ => (r.int(200, 3000), r.int(200, 3000)),
        };
        s.apply(&[Op::SetProject { path: "/stage/width".into(), value: json!(w) }, Op::SetProject { path: "/stage/height".into(), value: json!(h) }], "画布").unwrap();
        let (kind, _, n) = *r.pick(&yunxin_engine::picture::SPLITS);
        let main = main_track(&s);
        let mut at = 0;
        let mut ops = Vec::new();
        let mut faces = Vec::new();
        for _ in 0..n {
            let len = r.int(1, 4) * SECOND;
            let mut c = Clip::new(Id::default(), Source::Solid { color: Color([r.below(256) as u8, 90, 90, 255]) }, at, 0, len);
            at += len;
            let t = &mut c.visual.transform;
            (t.flip_h, t.flip_v) = (r.chance(0.3), r.chance(0.15));
            if r.chance(0.4) {
                (t.x, t.y, t.scale_x, t.scale_y) = (r.int(-200, 200) as f64, r.int(-200, 200) as f64, 0.8, 0.8);
                c.visual.crop.left = 0.05;
            }
            if r.chance(0.3) {
                c.keyframes.insert(Prop::X, vec![Keyframe { at: 0, value: 10.0, ease: Default::default() }, Keyframe { at: len / 2, value: -30.0, ease: Default::default() }]);
            }
            let face = if r.chance(0.8) {
                let (fw, fh) = (r.real(0.05, 0.4), r.real(0.05, 0.4));
                let b = [r.real(0.0, 1.0 - fw), r.real(0.0, 1.0 - fh), fw, fh];
                c.face_mask = Some(face_plan(len, b));
                (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)
            } else {
                yunxin_engine::picture::TOP_THIRD
            };
            faces.push(face);
            ops.push(Op::AddClip { track: main.clone(), clip: c });
        }
        let ids = s.apply(&ops, "放画面").unwrap();
        let before: Vec<Value> = ids.iter().map(|i| layout_of(&s, &find(&s, i))).collect();
        let mut kinds = vec![kind];
        if r.chance(0.5) {
            let other: Vec<&str> = yunxin_engine::picture::SPLITS.iter().filter(|x| x.2 == n && x.0 != kind).map(|x| x.0).collect();
            if let Some(o) = other.first() {
                kinds.push(o);
                kinds.push(kind);
            }
        }
        for k in &kinds {
            let mut order = ids.clone();
            for i in (1..order.len()).rev() {
                order.swap(i, r.below(i + 1));
            }
            let got = run(&mut s, "yunxin.pic-split", json!({ "kind": k, "clips": order.iter().map(Id::as_str).collect::<Vec<_>>() }));
            for cell in got.data["cells"].as_array().unwrap() {
                let id = Id::from(cell["id"].as_str().unwrap());
                let i = ids.iter().position(|x| *x == id).unwrap();
                let c = find(&s, &id);
                let want = [cell["x"].as_f64().unwrap(), cell["y"].as_f64().unwrap(), cell["x"].as_f64().unwrap() + cell["w"].as_f64().unwrap(), cell["y"].as_f64().unwrap() + cell["h"].as_f64().unwrap()];
                let (vis, face) = shown(&c, (w as f64, h as f64), (w as f64, h as f64), faces[i], false);
                let say = format!("种子 {} 第 {case} 组：画布 {w}×{h} {k}，{id} 脸 {:?} 镜像 {:?}", SEED ^ 60, faces[i], (c.visual.transform.flip_h, c.visual.transform.flip_v));
                for j in 0..4 {
                    assert!((vis[j] - want[j]).abs() < 1.0, "{say}：看得见的 {vis:?} 没盖满格子 {want:?}");
                }
                assert!(face.0 > want[0] - 1.0 && face.0 < want[2] + 1.0 && face.1 > want[1] - 1.0 && face.1 < want[3] + 1.0, "{say}：脸 {face:?} 不在格子 {want:?} 里");
                let (cw, ch) = (want[2] - want[0], want[3] - want[1]);
                let k2 = (cw / w as f64).max(ch / h as f64);
                let room = |a: f64, d: f64, c: f64| a * d - c / 2.0 >= 0.0 && a * d - c / 2.0 <= d - c;
                if room(faces[i].0, w as f64 * k2, cw) {
                    assert!((face.0 - (want[0] + cw / 2.0)).abs() < 1.0, "{say}：横向放得下，脸 {face:?} 没在格子 {want:?} 正中");
                }
                if room(faces[i].1, h as f64 * k2, ch) {
                    assert!((face.1 - (want[1] + ch / 2.0)).abs() < 1.0, "{say}：竖向放得下，脸 {face:?} 没在格子 {want:?} 正中");
                }
                cells_checked += 1;
            }
        }
        run(&mut s, "yunxin.pic-split", json!({ "kind": "off", "clips": ids.iter().map(Id::as_str).collect::<Vec<_>>() }));
        let again = s.run("yunxin.pic-split", &json!({ "kind": "off", "clips": ids.iter().map(Id::as_str).collect::<Vec<_>>() }), &Reporter::silent());
        assert!(again.as_ref().err().is_some_and(|e| e.message.contains("没有分屏")), "种子 {} 第 {case} 组：去掉分屏以后再去掉一次该报没有分屏，回 {:?}", SEED ^ 60, again.as_ref().map(|r| r.lines.clone()).map_err(|e| e.message.clone()));
        for (i, id) in ids.iter().enumerate() {
            let now = layout_of(&s, &find(&s, id));
            assert!(near_json(&now, &before[i]), "种子 {} 第 {case} 组（{kinds:?}）：{id} 去掉分屏没回到原样\n  原来 {}\n  现在 {now}", SEED ^ 60, before[i]);
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    eprintln!("分屏真跑 {cells_checked} 格");
}

#[test]
fn 分屏去掉_逐字节回到原样() {
    let mut r = Rng::new(SEED ^ 61);
    for case in 0..40 {
        let (mut s, dir) = session(&format!("split-exact-{case}"));
        let main = main_track(&s);
        let mut ops = Vec::new();
        for k in 0..2 {
            let mut c = Clip::new(Id::default(), Source::Solid { color: Color([200, 90, 90, 255]) }, k * SECOND, 0, SECOND);
            let t = &mut c.visual.transform;
            (t.x, t.y, t.scale_x, t.scale_y) = (r.real(-300.0, 300.0), r.real(-300.0, 300.0), r.real(0.5, 1.5), r.real(0.5, 1.5));
            c.visual.crop.left = r.real(0.0, 0.2);
            ops.push(Op::AddClip { track: main.clone(), clip: c });
        }
        let ids = s.apply(&ops, "放画面").unwrap();
        let before: Vec<Value> = ids.iter().map(|i| layout_of(&s, &find(&s, i))).collect();
        let list: Vec<&str> = ids.iter().map(Id::as_str).collect();
        run(&mut s, "yunxin.pic-split", json!({ "kind": "lr", "clips": list }));
        run(&mut s, "yunxin.pic-split", json!({ "kind": "off", "clips": list }));
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(layout_of(&s, &find(&s, id)), before[i], "种子 {} 第 {case} 组：{id}", SEED ^ 61);
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn 分屏_铺满过的画面也正好盖满自己那一格() {
    let (mut s, dir) = session("split-cover");
    for (name, size) in [("wide", "320x180"), ("tall", "180x320")] {
        let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=0x8a3a30:s={size}"), "-frames:v", "1"]).arg(s.abs(&format!("assets/{name}.png"))).status().unwrap().success();
        assert!(ok, "ffmpeg 没画出图");
    }
    let mut r = Rng::new(SEED ^ 62);
    for case in 0..12 {
        let (w, h) = *r.pick(&[(1080i64, 1920i64), (1920, 1080)]);
        s.apply(&[Op::SetProject { path: "/stage/width".into(), value: json!(w) }, Op::SetProject { path: "/stage/height".into(), value: json!(h) }], "画布").unwrap();
        let (kind, _, n) = *r.pick(&yunxin_engine::picture::SPLITS);
        let main = main_track(&s);
        let at = yunxin_core::duration(s.project()) + SECOND;
        let mut ops = Vec::new();
        let mut sizes = Vec::new();
        for k in 0..n as i64 {
            let (name, sz) = if r.chance(0.5) { ("wide", (320.0, 180.0)) } else { ("tall", (180.0, 320.0)) };
            let mut c = Clip::new(Id::default(), Source::Image { path: format!("assets/{name}.png") }, at + k * SECOND, 0, SECOND);
            c.visual.fill = Some(yunxin_core::ClipFill::Cover);
            sizes.push(sz);
            ops.push(Op::AddClip { track: main.clone(), clip: c });
        }
        let ids = s.apply(&ops, "放图").unwrap();
        let got = run(&mut s, "yunxin.pic-split", json!({ "kind": kind, "clips": ids.iter().map(Id::as_str).collect::<Vec<_>>() }));
        for cell in got.data["cells"].as_array().unwrap() {
            let id = Id::from(cell["id"].as_str().unwrap());
            let i = ids.iter().position(|x| *x == id).unwrap();
            let want = [cell["x"].as_f64().unwrap(), cell["y"].as_f64().unwrap(), cell["x"].as_f64().unwrap() + cell["w"].as_f64().unwrap(), cell["y"].as_f64().unwrap() + cell["h"].as_f64().unwrap()];
            let (vis, _) = shown(&find(&s, &id), sizes[i], (w as f64, h as f64), (0.5, 0.5), true);
            for j in 0..4 {
                assert!((vis[j] - want[j]).abs() < 1.0, "种子 {} 第 {case} 组：画布 {w}×{h} {kind}，素材 {:?} 铺满过：看得见的 {vis:?}，格子 {want:?}", SEED ^ 62, sizes[i]);
            }
        }
    }
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}


struct Voice {
    each: f64,
}
impl yunxin_engine::Speaker for Voice {
    fn voices(&self) -> yunxin_core::Result<Vec<Value>> {
        Ok(vec![])
    }
    fn speak(&self, req: &yunxin_ai::tts::VoiceRequest, _: &Reporter) -> yunxin_core::Result<(yunxin_ai::tts::Speech, Option<String>)> {
        let lines = yunxin_ai::tts::sentences(&req.text);
        let pcm = vec![0f32; (24_000.0 * self.each) as usize * lines.len().max(1)];
        let cues: Vec<yunxin_ai::tts::Cue> = lines.iter().enumerate().map(|(i, t)| yunxin_ai::tts::Cue { from: i as f64 * self.each, to: (i as f64 + 0.9) * self.each, text: t.clone() }).collect();
        Ok((yunxin_ai::tts::Speech { wav: yunxin_ai::tts::wav::encode(&pcm), seconds: self.each * lines.len() as f64, sentences: cues.clone(), cues, missed: vec![], engine: "say".into(), voice: "Tingting".into() }, None))
    }
}

fn ad_fields(r: &mut Rng, kind: &str) -> Value {
    let words = ["手工桂花糕", "开业大酬宾", "全场八折", "满一百送二十", "现做现卖|每天早上出锅", "39.9元", "12月31日", "星河小铺", "138 0000 0000", "西安市雁塔区某某路 88 号", "", "很长".repeat(30).leak()];
    let mut f = json!({});
    let need = if kind == "promo" { "title" } else { "name" };
    if r.chance(0.9) {
        f[need] = json!(*r.pick(&words[..4]));
    }
    for k in ["price", "now", "was", "deadline", "brand", "phone", "address", "cta", "button", "tagline"] {
        if r.chance(0.4) {
            f[k] = json!(*r.pick(&words));
        }
    }
    for k in ["points", "offers"] {
        if r.chance(0.5) {
            f[k] = json!((0..r.below(4)).map(|_| *r.pick(&words)).collect::<Vec<_>>());
        }
    }
    if r.chance(0.3) {
        f["voice"] = json!(false);
    }
    if r.chance(0.3) {
        f["captions"] = json!(r.chance(0.5));
    }
    if r.chance(0.3) {
        f["shape"] = json!(*r.pick(&["landscape", "portrait"]));
    }
    if r.chance(0.3) {
        let themes: Vec<String> = yunxin_templates::make::sets().into_iter().find(|s| s.id == kind).unwrap().themes.iter().map(|t| t.0.to_string()).collect();
        f["theme"] = json!(r.pick(&themes));
    }
    if r.chance(0.5) {
        f["music"] = json!(false);
    }
    if r.chance(0.2) {
        f["mode"] = json!(*r.pick(&["append", "replace", "again"]));
    }
    f
}

fn film_of(s: &Session, kind: &str) -> Option<Clip> {
    s.project().tracks.iter().flat_map(|t| &t.clips).filter(|c| matches!(&c.source, Source::Template { template, .. } if template == &format!("make:{kind}"))).min_by_key(|c| c.start).cloned()
}

fn voice_clips(s: &Session) -> Vec<Id> {
    s.project().tracks.iter().filter(|t| t.name == "一键配音" || t.name == "一键配音字幕").flat_map(|t| &t.clips).map(|c| c.id.clone()).collect()
}

#[test]
fn 一键成片_没ai时ask为false从不交题_交题和出错时草稿不动() {
    let mut r = Rng::new(SEED ^ 70);
    let (mut asked, mut done, mut failed) = (0, 0, 0);
    for case in 0..24 {
        let (mut s, dir) = session(&format!("oneclick-{case}"));
        if r.chance(0.7) {
            s.speaker = Some(Box::new(Voice { each: r.real(0.3, 3.0) }));
        }
        if r.chance(0.4) {
            let t = main_track(&s);
            s.apply(&[Op::AddClip { track: t, clip: Clip::new(Id::default(), Source::Solid { color: Color([20, 20, 200, 255]) }, 0, 0, 2 * SECOND) }], "原来的画面").unwrap();
        }
        for round in 0..r.int(1, 3) {
            let kind = *r.pick(&["koubo", "product", "promo"]);
            let fields = if kind == "koubo" { json!({ "title": "标题" }) } else { ad_fields(&mut r, kind) };
            let say = format!("种子 {} 第 {case} 组第 {round} 次：{kind} {fields}", SEED ^ 70);
            let (before, depth) = (serde_json::to_string(s.project()).unwrap(), s.editor.depth());
            let no_ask = r.chance(0.7);
            let mut input = json!({ "kind": kind, "fields": fields });
            if no_ask {
                input["ask"] = json!(false);
            }
            match s.run("yunxin.one-click", &input, &Reporter::silent()) {
                Ok(got) if got.data.get("ask").is_some_and(|a| !a.is_null()) => {
                    assert!(!no_ask, "{say}：ask:false 还是交题了：{}", got.text());
                    assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{say}：交题时草稿变了");
                    assert_eq!(s.editor.depth(), depth, "{say}：交题时撤销记录变了");
                    asked += 1;
                }
                Ok(got) => {
                    assert_eq!(s.editor.depth(), depth + 1, "{say}：一键成片应该正好一步撤销：{}", got.text());
                    done += 1;
                }
                Err(e) => {
                    assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{say}：报错（{}）草稿却变了", e.message);
                    assert_eq!(s.editor.depth(), depth, "{say}：报错（{}）撤销记录却变了", e.message);
                    failed += 1;
                }
            }
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    eprintln!("一键成片：交题 {asked}、做好 {done}、报错 {failed}");
    assert!(asked > 0 && done > 0 && failed > 0, "三种结果都要碰到：{asked} {done} {failed}");
}

#[test]
fn 一键成片_去掉配音只拿掉配音_整个撤回逐字节回到做之前() {
    let mut r = Rng::new(SEED ^ 71);
    let mut rounds = 0;
    for case in 0..14 {
        let (mut s, dir) = session(&format!("oneclick-undo-{case}"));
        s.speaker = Some(Box::new(Voice { each: r.real(0.3, 2.5) }));
        let start = serde_json::to_string(s.project()).unwrap();
        let mut made_any = false;
        for round in 0..r.int(1, 3) {
            let kind = *r.pick(&["product", "promo"]);
            let mut fields = ad_fields(&mut r, kind);
            fields[if kind == "promo" { "title" } else { "name" }] = json!("开业大酬宾");
            fields.as_object_mut().unwrap().remove("mode");
            let say = format!("种子 {} 第 {case} 组第 {round} 次：{kind} {fields}", SEED ^ 71);
            let got = match s.run("yunxin.one-click", &json!({ "kind": kind, "ask": false, "fields": fields }), &Reporter::silent()) {
                Ok(g) => g,
                Err(e) => panic!("{say}：{}", e.message),
            };
            made_any = true;
            rounds += 1;
            let film = film_of(&s, kind).unwrap_or_else(|| panic!("{say}：没有模板片段：{}", got.text()));
            let Source::Template { params, .. } = &film.source else { unreachable!() };
            let voice_on = fields.get("voice") != Some(&json!(false));
            let captions = voice_on && fields.get("captions") != Some(&json!(false));
            assert_eq!(params["captions"] == json!(true), captions, "{say}：模板让不让出字幕那条不对");
            assert_eq!(got.data["film"]["captions"], captions);
            let cap = s.project().tracks.iter().find(|t| t.name == "一键配音字幕" && !t.clips.is_empty());
            assert_eq!(cap.is_some(), captions, "{say}：配音字幕有没有不对");
            if let Some(t) = cap {
                let st = &s.project().stage;
                let y = t.caption_style.as_ref().unwrap().transform.y;
                let want = if st.width > st.height { yunxin_render_text::caption::Place::Bottom.center_y(st.width, st.height) as f64 } else { ((0.72 + 0.80) / 2.0 - 0.5) * st.height as f64 };
                assert!((y - want).abs() < 1.0, "{say}：配音字幕在 {y}，该在 {want}");
                let (a, b) = yunxin_templates::instance::CAPTION_BAND;
                if st.height > st.width {
                    assert!(y / st.height as f64 + 0.5 > a as f64 && y / st.height as f64 + 0.5 < b as f64, "{say}：字幕中心不在让出来的那条里");
                }
            }
            if r.chance(0.5) {
                let mine = voice_clips(&s);
                let others = |s: &Session| -> Vec<String> { s.project().tracks.iter().filter(|t| t.name != "一键配音" && t.name != "一键配音字幕").map(|t| serde_json::to_string(t).unwrap()).collect() };
                let (keep, depth) = (others(&s), s.editor.depth());
                match s.run("yunxin.auto-clean", &json!({ "what": "voice" }), &Reporter::silent()) {
                    Ok(_) => {
                        assert!(!mine.is_empty(), "{say}：没有配音却说去掉了");
                        assert!(voice_clips(&s).is_empty(), "{say}：配音没去干净");
                        assert_eq!(others(&s), keep, "{say}：去掉配音动了别的轨");
                        assert_eq!(s.editor.depth(), depth + 1, "{say}：去掉配音不是一步撤销");
                    }
                    Err(e) => assert!(mine.is_empty() && e.message.contains("没有一键成片配的音"), "{say}：{}", e.message),
                }
            }
            if r.chance(0.3) {
                let t = main_track(&s);
                let end = yunxin_core::duration(s.project());
                s.apply(&[Op::AddClip { track: t, clip: Clip::new(Id::default(), Source::Solid { color: Color([0, 120, 0, 255]) }, end, 0, SECOND) }], "手动加一段").unwrap();
            }
        }
        if made_any {
            run(&mut s, "yunxin.auto-undo", json!({}));
            assert_eq!(serde_json::to_string(s.project()).unwrap(), start, "种子 {} 第 {case} 组：整个撤回没回到做之前", SEED ^ 71);
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    eprintln!("一键成片 {rounds} 次");
}

#[test]
fn 一键成片_没配上音_模板不让出字幕那条() {
    let mut r = Rng::new(SEED ^ 72);
    for case in 0..6 {
        let (mut s, dir) = session(&format!("oneclick-novoice-{case}"));
        let kind = *r.pick(&["product", "promo"]);
        let fields = json!({ "name": "手工桂花糕", "title": "开业大酬宾", "music": false });
        let got = run(&mut s, "yunxin.one-click", json!({ "kind": kind, "ask": false, "fields": fields }));
        assert!(got.text().contains("没配上音"), "{}", got.text());
        let film = film_of(&s, kind).unwrap();
        let Source::Template { params, .. } = &film.source else { unreachable!() };
        assert!(params.get("captions").is_none(), "{kind}：没配上音，片子里没有配音字幕，模板却让出了字幕那条：{params}");
        assert_eq!(got.data["film"]["captions"], false);
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}


fn fake_separation(s: &mut Session, dir: &std::path::Path) -> String {
    let speech = dir.join("_speech/程序/v1/bin");
    std::fs::create_dir_all(&speech).unwrap();
    std::fs::write(speech.join("sherpa-onnx-offline-source-separation"), b"").unwrap();
    let sep = dir.join("_sep");
    std::fs::create_dir_all(&sep).unwrap();
    for f in ["vocals.onnx", "accompaniment.onnx"] {
        std::fs::write(sep.join(f), b"").unwrap();
    }
    s.config.speech_dir = Some(dir.join("_speech"));
    s.config.separation_dir = Some(sep);
    let rel = "assets/v.mp4".to_string();
    std::fs::write(s.abs(&rel), b"not really a video").unwrap();
    let key = yunxin_media::file_key(&s.abs(&rel)).unwrap();
    let out = s.abs(&format!("assets/云鑫/人声分离/{key}-0-2"));
    std::fs::create_dir_all(&out).unwrap();
    for f in ["vocals.wav", "accompaniment.wav"] {
        std::fs::write(out.join(f), yunxin_ai::tts::wav::encode(&vec![0.0f32; 24_000 * 6])).unwrap();
    }
    rel
}


#[test]
fn 功能自己起的轨道id_跟别的时间线都不撞() {
    let mut r = Rng::new(SEED ^ 80);
    let prefixes = ["cap", "split", "beatfx", "music", "dub", "dubcap", "voice", "pack", "tpl"];
    let mut runs = 0;
    for case in 0..6 {
        let dir = temp(&format!("ids-{case}"));
        let lib = dir.join("_lib");
        std::fs::create_dir_all(lib.join("music")).unwrap();
        std::fs::write(lib.join("music/m1.wav"), yunxin_ai::tts::wav::encode(&vec![0.01f32; 24_000 * 12])).unwrap();
        std::fs::write(lib.join("index.json"), json!({ "music": [{ "id": "m1", "file": "music/m1.wav", "license": "CC0-1.0", "mood": "温暖", "seconds": 12, "name": "测试曲" }] }).to_string()).unwrap();
        let mut s = Session::create(&dir, "撞号", Config { library_dir: Some(lib), ..bare() }).unwrap();
        s.autosave = false;
        s.speaker = Some(Box::new(Voice { each: 0.5 }));
        let video = fake_separation(&mut s, &dir);
        let mut ops = Vec::new();
        for p in prefixes {
            for n in 1..=60 {
                if r.chance(0.6) {
                    let id = Id::from(format!("{p}{n}").as_str());
                    match r.below(3) {
                        0 => ops.push(Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(id) }),
                        1 => ops.push(Op::AddMarker { at: n * SECOND, label: "占号".into(), id: Some(id) }),
                        _ => {
                            let t = Id::from(format!("hold-{p}{n}").as_str());
                            ops.push(Op::AddTrack { kind: TrackKind::Video, at: None, name: String::new(), id: Some(t.clone()) });
                            ops.push(Op::AddClip { track: t, clip: Clip::new(id, Source::Solid { color: Color([1, 2, 3, 255]) }, 0, 0, SECOND) });
                        }
                    }
                }
            }
        }
        s.apply(&ops, "占号").unwrap();
        let taken: std::collections::HashSet<String> = ops.iter().filter_map(|o| match o {
            Op::AddTrack { id: Some(i), .. } | Op::AddMarker { id: Some(i), .. } => Some(i.0.clone()),
            Op::AddClip { clip, .. } => Some(clip.id.0.clone()),
            _ => None,
        }).collect();
        run(&mut s, "yunxin.timeline-new", json!({ "name": "乙" }));
        let main = main_track(&s);
        s.apply(&[
            Op::AddClip { track: main.clone(), clip: Clip::new(Id::default(), Source::Video { path: video.clone(), duration: Some(6 * SECOND) }, 0, 0, 3 * SECOND) },
            Op::AddClip { track: main.clone(), clip: Clip::new(Id::default(), Source::Solid { color: Color([200, 0, 0, 255]) }, 3 * SECOND, 0, 3 * SECOND) },
            Op::AddClip { track: main.clone(), clip: Clip::new(Id::default(), Source::Solid { color: Color([0, 0, 200, 255]) }, 6 * SECOND, 0, 3 * SECOND) },
        ], "乙的画面").unwrap();
        std::fs::write(s.abs("assets/字幕.srt"), "1\n00:00:00,000 --> 00:00:01,500\n第一句\n\n2\n00:00:02,000 --> 00:00:03,000\n第二句\n").unwrap();
        let pics: Vec<String> = s.project().tracks.iter().find(|t| t.main).unwrap().clips.iter().map(|c| c.id.0.clone()).collect();
        let mut steps: Vec<(&str, Value)> = vec![
            ("yunxin.caption-import", json!({ "path": "assets/字幕.srt" })),
            ("yunxin.auto-music", json!({})),
            ("yunxin.pic-split", json!({ "kind": "lr", "clips": pics[1..] })),
            ("yunxin.make-voice", json!({ "text": "你好。今天说两句。", "at": 0.5 })),
            ("yunxin.voice", json!({ "clips": [pics[0]], "mode": "vocals" })),
            ("yunxin.make-film", json!({ "template": "talk", "title": "标题" })),
        ];
        for i in (1..steps.len()).rev() {
            steps.swap(i, r.below(i + 1));
        }
        steps.push(("yunxin.caption-translate", json!({ "to": "en", "lines": ["first", "second"] })));
        steps.push(("yunxin.beat-fx", json!({ "fx": "shake" })));
        for (name, input) in steps {
            if name == "yunxin.beat-fx" {
                let marks: Vec<Op> = (0..8).map(|k| Op::AddMarker { at: 250_000 + k * 500_000, label: "节拍".into(), id: None }).collect();
                s.apply(&marks, "节拍").unwrap();
            }
            let before: Vec<Id> = s.project().tracks.iter().map(|t| t.id.clone()).collect();
            let say = format!("种子 {} 第 {case} 组 {name}（甲占了 {} 个 id）", SEED ^ 80, taken.len());
            s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{say}：{}", e.message));
            for t in s.project().tracks.iter().filter(|t| !before.contains(&t.id)) {
                assert!(!taken.contains(&t.id.0), "{say}：新开的轨道 {} 跟第一条时间线上的撞了", t.id);
            }
            runs += 1;
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    eprintln!("自己开轨道的功能跑了 {runs} 次");
}


#[test]
fn 抠像限制_模式2和4一律拒绝_别的不被挡_穷举() {
    let (mut s, dir) = session("cutout");
    let main = main_track(&s);
    let pic = s.apply(&[Op::AddClip { track: main, clip: Clip::new(Id::default(), Source::Image { path: "assets/p.png".into() }, 0, 0, 2 * SECOND) }], "图").unwrap()[0].clone();
    let mut cases = 0;
    for customer in [false, true] {
        s.config.customer = customer;
        for mode in 0..=4 {
            for off in [false, true] {
                for clips in [None, Some(vec![pic.0.clone()]), Some(vec!["没有这段".to_string()])] {
                    let mut input = json!({ "mode": mode });
                    if off {
                        input["off"] = json!(true);
                    }
                    if let Some(c) = &clips {
                        input["clips"] = json!(c);
                    }
                    let before = serde_json::to_string(s.project()).unwrap();
                    let got = s.run("yunxin.pic-cutout", &input, &Reporter::silent());
                    let say = format!("模式限制 {customer} 输入 {input}");
                    let gated = customer && matches!(mode, 2 | 4) && !off;
                    match &got {
                        Err(e) if gated => {
                            assert!(e.message.contains("当前版本不支持该抠像模式"), "{say}：{}", e.message);
                            assert!(!e.message.contains("放在") && !e.message.contains(".onnx"), "{say}：报错还在教人手放模型：{}", e.message);
                            assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{say}：被挡了草稿却变了");
                        }
                        Ok(r) if gated => panic!("{say}：受限模式选 {mode} 应该被挡：{}", r.text()),
                        Err(e) => assert!(!e.message.contains("当前版本不支持该抠像模式"), "{say}：不该被模式限制拦截：{}", e.message),
                        Ok(_) => {}
                    }
                    if mode == 3 && !off && clips.as_ref().is_none_or(|c| c[0] == pic.0) {
                        assert!(got.is_ok(), "{say}：色度抠像不要模型，该做得成：{:?}", got.err().map(|e| e.message));
                        s.undo().unwrap();
                    }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 60);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 限制模式_给外面ai的功能表不列没授权的抠像模式() {
    use yunxin_mcp::Editor;
    let (mut s, dir) = session("cutout-mcp");
    s.config.customer = true;
    let one = yunxin_engine::OneSession::new(s);
    let list = one.actions().unwrap();
    let a = list.iter().find(|a| a.id == "yunxin.pic-cutout").unwrap();
    let modes = a.input["properties"]["mode"]["enum"].as_array().unwrap();
    assert!(!modes.contains(&json!(2)) && !modes.contains(&json!(4)), "功能表里还能选：{modes:?}（{}）", a.description);
    assert_eq!(modes, &[json!(1), json!(0), json!(3)]);
    for field in ["labels", "labels_en"] {
        let labels = &a.input["properties"]["mode"][field];
        assert!(labels.get("2").is_none() && labels.get("4").is_none());
    }
    assert!(!a.description.contains("精细主体") && !a.description.contains("边缘精修") && !a.description.contains("额外模型"));
    one.session().config.customer = false;
    let full = one.actions().unwrap().into_iter().find(|a| a.id == "yunxin.pic-cutout").unwrap();
    assert_eq!(full.input["properties"]["mode"]["enum"], json!([1, 4, 2, 0, 3]));
    drop(one);
    std::fs::remove_dir_all(&dir).unwrap();
}


fn separated(s: &Session, video: &Id) -> Vec<Clip> {
    let link = find(s, video).link;
    s.project().tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).filter(|c| link.is_some() && c.link == link).cloned().collect()
}

#[test]
fn 人声分离_做几次都不撞id_做一次再还原回到分离前() {
    let mut r = Rng::new(SEED ^ 90);
    for case in 0..12 {
        let (mut s, dir) = session(&format!("sep-{case}"));
        let video = fake_separation(&mut s, &dir);
        let main = main_track(&s);
        let mut c = Clip::new(Id::default(), Source::Video { path: video, duration: Some(6 * SECOND) }, 0, 0, r.int(1, 5) * SECOND);
        c.audio.volume = (r.real(0.2, 2.0) * 100.0).round() / 100.0;
        let id = s.apply(&[Op::AddClip { track: main, clip: c }], "视频").unwrap()[0].clone();
        let before = serde_json::to_string(s.project()).unwrap();
        let times = r.int(1, 4);
        for k in 0..times {
            let mode = *r.pick(&["vocals", "accompaniment"]);
            let say = format!("种子 {} 第 {case} 组第 {k} 次 {mode}", SEED ^ 90);
            s.run("yunxin.voice", &json!({ "clips": [id.as_str()], "mode": mode }), &Reporter::silent()).unwrap_or_else(|e| panic!("{say}：{}", e.message));
            let p = s.project();
            let all: Vec<&Id> = p.tracks.iter().flat_map(|t| t.clips.iter().map(|c| &c.id).chain(std::iter::once(&t.id))).collect();
            assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), all.len(), "{say}：id 重了");
            assert_eq!(find(&s, &id).audio.volume, 0.0, "{say}：视频原声该静音");
        }
        if times == 1 {
            run(&mut s, "yunxin.voice", json!({ "clips": [id.as_str()], "mode": "off" }));
            let now: Value = serde_json::to_value(s.project()).unwrap();
            let was: Value = serde_json::from_str(&before).unwrap();
            assert_eq!(now["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).collect::<Vec<_>>(), was["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).collect::<Vec<_>>(), "种子 {} 第 {case} 组：做一次再还原没回到分离前", SEED ^ 90);
        }
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn 人声分离_分离两次再还原原声_回到分离前() {
    let mut r = Rng::new(SEED ^ 91);
    for case in 0..8 {
        let (mut s, dir) = session(&format!("sep2-{case}"));
        let video = fake_separation(&mut s, &dir);
        let main = main_track(&s);
        let mut c = Clip::new(Id::default(), Source::Video { path: video, duration: Some(6 * SECOND) }, 0, 0, 3 * SECOND);
        c.audio.volume = (r.real(0.2, 2.0) * 100.0).round() / 100.0;
        let vol = c.audio.volume;
        let id = s.apply(&[Op::AddClip { track: main, clip: c }], "视频").unwrap()[0].clone();
        let modes: Vec<&str> = (0..r.int(2, 3)).map(|_| *r.pick(&["vocals", "accompaniment"])).collect();
        let reserved = Id(format!("{id}-{}", if modes[0] == "vocals" { "vocals" } else { "music" }));
        if case == 0 {
            s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(reserved.clone()) }], "音频轨").unwrap();
        }
        let selection = |s: &Session| {
            let mut clips = vec![id.clone()];
            if case < 4 {
                clips.extend(separated(s, &id).into_iter().map(|c| c.id));
                if case % 2 == 0 {
                    clips.reverse();
                }
                clips.push(id.clone());
            }
            clips
        };
        for m in &modes {
            let clips = selection(&s);
            run(&mut s, "yunxin.voice", json!({ "clips": clips, "mode": m }));
            let audio = separated(&s, &id);
            assert_eq!(audio.len(), 1);
            assert_eq!(audio[0].audio.volume, vol);
            assert!(audio[0].source.path().unwrap().ends_with(if *m == "vocals" { "/vocals.wav" } else { "/accompaniment.wav" }));
        }
        s.save().unwrap();
        let config = s.config.clone();
        drop(s);
        let mut s = Session::open(&dir, config).unwrap();
        let clips = selection(&s);
        run(&mut s, "yunxin.voice", json!({ "clips": clips, "mode": "off" }));
        if case == 0 {
            assert!(s.project().tracks.iter().any(|t| t.id == reserved));
        }
        let say = format!("种子 {} 第 {case} 组：音量 {vol} 的视频分离 {modes:?} 再还原", SEED ^ 91);
        assert_eq!(find(&s, &id).audio.volume, vol, "{say}：视频的原声没回来");
        assert!(separated(&s, &id).is_empty(), "{say}：拆出来的还留着：{:?}", separated(&s, &id).iter().map(|c| c.id.clone()).collect::<Vec<_>>());
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}


#[test]
fn 曲线变速_乱写的点_要么拒绝不动_要么片段正常() {
    let mut r = Rng::new(SEED ^ 100);
    let (mut s, dir) = session("curve");
    let main = main_track(&s);
    let mut ops = Vec::new();
    for k in 0..3 {
        ops.push(Op::AddClip { track: main.clone(), clip: Clip::new(Id::default(), Source::Video { path: "assets/v.mp4".into(), duration: Some(20 * SECOND) }, k * 4 * SECOND, SECOND, 4 * SECOND) });
    }
    let ids = s.apply(&ops, "视频").unwrap();
    let (mut ok, mut no) = (0, 0);
    for case in 0..800 {
        let n = r.below(6);
        let num = |r: &mut Rng| -> f64 {
            match r.below(8) {
                0 => 0.0,
                1 => -r.real(0.0, 5.0),
                2 => r.real(0.0, 1e6),
                3 => 1.0,
                4 => 0.1,
                5 => 10.0,
                _ => r.real(0.0, 12.0),
            }
        };
        let mut pts: Vec<[f64; 2]> = (0..n).map(|_| [if r.chance(0.7) { r.unit() } else { num(&mut r) }, num(&mut r)]).collect();
        if n >= 2 && r.chance(0.6) {
            pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
            pts[0][0] = 0.0;
            pts[n - 1][0] = 1.0;
        }
        let id = r.pick(&ids).clone();
        let (before, depth) = (serde_json::to_string(s.project()).unwrap(), s.editor.depth());
        let was = yunxin_core::query::find_clip(s.project(), &id).unwrap_or_else(|| panic!("第 {case} 个：没有 {id}，片段有 {:?}", clip_ids(&s))).1.clone();
        let say = format!("种子 {} 第 {case} 个：{id} 曲线 {pts:?}", SEED ^ 100);
        match s.run("yunxin.motion-edit", &json!({ "clip": id.as_str(), "curve": pts }), &Reporter::silent()) {
            Err(_) => {
                assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{say}：报错了草稿却变了");
                assert_eq!(s.editor.depth(), depth, "{say}");
                no += 1;
            }
            Ok(_) => {
                let c = find(&s, &id);
                assert!(c.len() > 0 && c.len() < 1_000 * SECOND, "{say}：长度 {}", c.len());
                assert_eq!((c.src_in, c.src_out), (was.src_in, was.src_out), "{say}：入出点变了");
                for t in &s.project().tracks {
                    for w in t.clips.windows(2) {
                        assert!(w[0].end() <= w[1].start, "{say}：{} 和 {} 重叠", w[0].id, w[1].id);
                    }
                }
                ok += 1;
                if std::env::var_os("PROPS_TRACE").is_some() {
                    eprintln!("{say} → 做成，速度 {:?}，长 {}", c.speed, c.len());
                }
                if s.editor.depth() > depth {
                    s.undo().unwrap();
                }
                assert_eq!(serde_json::to_string(s.project()).unwrap(), before, "{say}：撤销没回到原样");
            }
        }
    }
    eprintln!("曲线变速：做成 {ok}、拒绝 {no}");
    assert!(ok > 0 && no > 0);
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 曲线变速_放行的曲线原样用上_不悄悄改() {
    let (mut s, dir) = session("curve-silent");
    let main = main_track(&s);
    let id = s.apply(&[Op::AddClip { track: main, clip: Clip::new(Id::default(), Source::Video { path: "assets/v.mp4".into(), duration: Some(20 * SECOND) }, 0, SECOND, 4 * SECOND) }], "视频").unwrap()[0].clone();
    for curve in [json!([[0, 1], [1, 50]]), json!([[0, 1], [0.5, -2], [1, 1]]), json!([[0, 1], [1.5, 2], [1, 1]])] {
        let before = s.editor.depth();
        let issues = yunxin_engine::inputs::check("yunxin.motion-edit", &json!({ "clip": id.as_str(), "curve": curve }));
        assert!(issues.iter().any(|x| x.contains("curve[1]")));
        if let Ok(got) = s.run("yunxin.motion-edit", &json!({ "clip": id.as_str(), "curve": curve }), &Reporter::silent()) {
            let now = serde_json::to_value(&find(&s, &id).speed).unwrap();
            assert_eq!(now["curve"], curve, "给的曲线 {curve}，片段上是 {now}，回话：{}", got.text());
        }
        assert_eq!(s.editor.depth(), before);
    }
    let curve = json!([[0.0, 0.1], [1.0, 10.0]]);
    run(&mut s, "yunxin.motion-edit", json!({ "clip": id.as_str(), "curve": curve }));
    assert_eq!(serde_json::to_value(&find(&s, &id).speed).unwrap()["curve"], curve);
    let before = s.project().clone();
    let depth = s.editor.depth();
    for curve in [json!([[0, 1], [0.0001, 8], [1, 1]]), json!([[0.6, 2], [0.6, 3]]), json!([[0.9999, 2], [1, 3]])] {
        let bad = s.run("yunxin.motion-edit", &json!({ "clip": id.as_str(), "curve": curve }), &Reporter::silent()).unwrap_err();
        assert!(bad.message.contains("curve") && bad.message.contains("太近"));
        assert_eq!(s.project(), &before);
        assert_eq!(s.editor.depth(), depth);
    }
    run(&mut s, "yunxin.motion-edit", json!({ "clip": id.as_str(), "curve": [[0.8, 3], [0.2, 2]] }));
    assert_eq!(find(&s, &id).speed, yunxin_core::Speed::Curve(vec![[0.0, 2.0], [0.2, 2.0], [0.8, 3.0], [1.0, 3.0]]));
    run(&mut s, "yunxin.motion-edit", json!({ "clip": id.as_str(), "curve": [] }));
    assert_eq!(find(&s, &id).speed, yunxin_core::Speed::Constant(1.0));
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}
