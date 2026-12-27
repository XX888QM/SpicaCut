
use serde_json::json;
use std::collections::BTreeMap;
use yunxin_core::{Clip, Id, Marker, Op, Reporter, TrackKind, Us, SECOND};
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
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const SEED: u64 = 0x5EED_2026_1218;

fn drums(bpm: f64, seconds: usize) -> Vec<f32> {
    let rate = 24_000.0;
    let (p, off) = (60.0 / bpm, 0.25);
    let mut seed: u32 = 7;
    (0..seconds * 24_000)
        .map(|i| {
            let t = i as f64 / rate;
            let (k, h) = (((t - off) % p + p) % p, ((t - off - p / 2.0) % p + p) % p);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut v = 0.0;
            if t >= off {
                v += 0.9 * (2.0 * std::f64::consts::PI * (55.0 * k + 120.0 * (1.0 - (-k * 40.0).exp()))).sin() * (-k * 9.0).exp();
            }
            if t >= off + p / 2.0 {
                v += 0.25 * (seed as f64 / 2f64.powi(32) * 2.0 - 1.0) * (-h * 70.0).exp();
            }
            v as f32
        })
        .collect()
}

const FILE: &str = "assets/drums-music.wav";

fn run(s: &mut Session, name: &str, input: serde_json::Value) -> yunxin_engine::Reply {
    s.run(name, &input, &Reporter::silent()).unwrap_or_else(|e| panic!("{name} {input}：{}", e.message))
}

fn music(s: &Session) -> Vec<Clip> {
    s.project().tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| &t.clips).cloned().collect()
}

fn beats_in(s: &Session, a: Us, b: Us) -> Vec<Us> {
    let mut v: Vec<Us> = s.project().markers.iter().filter(|m| m.label == "节拍" && m.at >= a && m.at <= b).map(|m| m.at).collect();
    v.sort_unstable();
    v
}

fn tail(s: &Session) -> Us {
    s.project().tracks.iter().flat_map(|t| &t.clips).map(Clip::end).max().unwrap_or(0)
}

fn put(s: &mut Session, src_in: Us, src_out: Us, at: Us) -> Id {
    let src = s.source_of(FILE).unwrap();
    let tid = Id::from(format!("drum{}", s.project().next_id + 1).as_str());
    s.apply(&[Op::AddTrack { kind: TrackKind::Audio, at: None, name: String::new(), id: Some(tid.clone()) }, Op::AddClip { track: tid, clip: Clip::new(Id::default(), src, at, src_in, src_out) }], "放鼓点").unwrap()[1].clone()
}

#[test]
fn 踩点_切开挪开复制换时间线以后再踩_都是换掉_别的不动() {
    let dir = std::env::temp_dir().join(format!("yx-props-efb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = Config { speech_dir: None, library_dir: None, face_model: None, separation_dir: None, matting_model: None, ..Config::from_env() };
    let mut s = Session::create(&dir, "踩点", cfg).unwrap();
    s.autosave = false;
    std::fs::write(s.abs(FILE), yunxin_ai::tts::wav::encode(&drums(120.0, 5))).unwrap();
    let tools = s.tools().unwrap();
    let pcm = yunxin_media::decode_audio(&tools, &s.abs(FILE), &yunxin_media::AudioOpts::new(yunxin_audio::beats::BEAT_RATE, 1)).unwrap();
    let found = yunxin_audio::beats::find(&pcm, 0.0);
    assert!(found.stable && found.beats.len() >= 8, "合成鼓点认不出拍子");
    let len = s.source_of(FILE).unwrap().duration().unwrap();
    let expect = |c: &Clip, every: usize| -> Vec<Us> {
        let mut v: Vec<Us> = found.beats.iter().enumerate().filter(|(k, _)| k % every == found.strong % every).filter_map(|(_, &m)| c.time_of_moment(m)).collect();
        v.sort_unstable();
        v
    };
    let mids: Vec<Us> = found.beats.windows(2).map(|w| (w[0] + w[1]) / 2).collect();
    let mut r = Rng::new(SEED ^ 50);
    let mut fresh: BTreeMap<Id, Vec<Us>> = BTreeMap::new();
    let mut mine: Vec<Marker> = Vec::new();
    let mut owned: BTreeMap<Id, Vec<(Us, Us)>> = BTreeMap::new();
    let mut did = [0usize; 6];
    let mut beaten = 0;
    let first = put(&mut s, 0, len, 0);
    let _ = first;
    let mut step = 0;
    while beaten < 16 {
        step += 1;
        let say = format!("种子 {} 第 {step} 步", SEED ^ 50);
        let clips = music(&s);
        let op = match step { 1 | 3 => 0, 2 => 3, _ => [0, 0, 0, 3, 3, 4, 5, 6, 7][r.below(9)] };
        did[match op { 0..=2 => 0, 3 => 1, 4 => 2, 5 => 3, 6 => 4, _ => 5 }] += 1;
        match op {
            0..=2 => {
                let c = r.pick(&clips).clone();
                let every = *r.pick(&[1usize, 2, 4]);
                let before: BTreeMap<Id, Vec<Us>> = fresh.iter().filter(|(id, _)| **id != c.id).map(|(id, v)| (id.clone(), v.clone())).collect();
                match s.run("yunxin.beats", &json!({ "clip": c.id.as_str(), "every": every }), &Reporter::silent()) {
                    Ok(_) => {}
                    Err(e) if e.message.contains("没认出节拍") => continue,
                    Err(e) => panic!("{say}：踩点失败：{}", e.message),
                }
                beaten += 1;
                let want = expect(&c, every);
                assert_eq!(beats_in(&s, c.start, c.end()), want, "{say}：给 {}（{}–{}）每 {every} 拍踩点，这一截的点不对", c.id, c.start, c.end());
                for (_, t) in owned.get(&c.id).into_iter().flatten().filter(|(_, t)| !want.contains(t)) {
                    assert!(!s.project().markers.iter().any(|m| m.label == "节拍" && m.at == *t), "{say}：{} 上次踩在 {t} 的点没换掉（叠出来了）", c.id);
                }
                owned.insert(c.id.clone(), found.beats.iter().enumerate().filter(|(k, _)| k % every == found.strong % every).filter_map(|(_, &m)| c.time_of_moment(m).map(|t| (m, t))).collect());
                for (id, pts) in &before {
                    let d = music(&s).into_iter().find(|x| &x.id == id).unwrap();
                    assert_eq!(&beats_in(&s, d.start, d.end()), pts, "{say}：踩 {} 时动了别的音乐 {id} 的点", c.id);
                }
                fresh.insert(c.id.clone(), want);
            }
            3 => {
                let c = r.pick(&clips).clone();
                let cuts: Vec<Us> = mids.iter().filter(|&&m| m > c.src_in + 100_000 && m < c.src_out - 100_000).filter_map(|&m| c.time_of_moment(m)).collect();
                if cuts.is_empty() {
                    continue;
                }
                let at = *r.pick(&cuts);
                let right = s.apply(&[Op::Split { clip: c.id.clone(), at }], "切开").unwrap()[0].clone();
                if let Some(o) = owned.remove(&c.id) {
                    for h in music(&s).into_iter().filter(|x| x.id == c.id || x.id == right) {
                        owned.insert(h.id.clone(), o.iter().copied().filter(|(m, _)| *m >= h.src_in && *m <= h.src_out).collect());
                    }
                }
                if fresh.remove(&c.id).is_some() {
                    for h in music(&s).into_iter().filter(|x| x.id == c.id || x.id == right) {
                        fresh.insert(h.id.clone(), beats_in(&s, h.start, h.end()));
                    }
                }
            }
            4 => {
                let c = r.pick(&clips).clone();
                let to = tail(&s) + r.int(0, 2) * SECOND;
                s.apply(&[Op::Move { clip: c.id.clone(), start: to, track: None }], "挪开").unwrap();
                fresh.remove(&c.id);
            }
            5 => {
                let c = r.pick(&clips).clone();
                let at = tail(&s) + r.int(0, 2) * SECOND;
                put(&mut s, c.src_in, c.src_out, at);
            }
            6 => {
                let at = r.int(0, tail(&s).max(1));
                let id = s.apply(&[Op::AddMarker { at, label: "我的".into(), id: None }], "加标记").unwrap()[0].clone();
                mine.push(s.project().markers.iter().find(|m| m.id == id).unwrap().clone());
            }
            _ => {
                let names: Vec<String> = s.project().timelines.iter().map(|t| t.name.clone()).collect();
                if names.len() < 3 && r.below(2) == 0 {
                    run(&mut s, "yunxin.timeline-new", json!({}));
                    put(&mut s, 0, len, 0);
                } else if names.len() > 1 {
                    run(&mut s, "yunxin.timeline-switch", json!({ "timeline": r.pick(&names) }));
                }
                let here: Vec<Id> = music(&s).iter().map(|c| c.id.clone()).collect();
                fresh.retain(|id, _| here.contains(id));
            }
        }
        let p = s.project();
        for m in &mine {
            assert!(p.all_markers().any(|x| x == m), "{say}：用户的标记 {m:?} 变了或没了");
        }
        let ids: Vec<&Id> = p.all_markers().map(|m| &m.id).collect();
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len(), "{say}：标记 id 重了");
    }
    eprintln!("踩点 {beaten} 次；挑到的操作（踩、切、挪、复制、标记、时间线）：{did:?}");
    drop(s);
    std::fs::remove_dir_all(&dir).unwrap();
}
